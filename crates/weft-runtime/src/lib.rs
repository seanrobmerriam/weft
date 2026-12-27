//! The Weft runtime.
//!
//! A [`Runtime`] holds component instances and one message queue. It runs exactly one
//! message at a time to completion: the action runs on a draft of the instance's state,
//! and on success the draft is committed, then the action's commands are started or
//! cancelled in the order it issued them. Effects themselves belong to a [`Host`]: the
//! client, the server and the test harness each plug in their own, and report results
//! back with [`Runtime::complete`], which queues the command's target message.
//!
//! Command names apply a policy when the same name is issued while one is running:
//! `latest` cancels the running one, `first` ignores the new one, and `queue` starts it
//! after the running one finishes. A cancelled command's late result is dropped.

mod view;

use std::collections::VecDeque;
use std::rc::Rc;

use weft_script::{CmdOp, CmdValue, Env, Machine, Program, Trap, Value};
use weft_types::hir::Policy;

pub use view::{Attr, Handler, View, ViewError};

/// Identifies a component instance.
pub type InstanceId = usize;

/// Identifies one running command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CmdHandle(pub u64);

/// Everything the runtime needs from its environment: running effects.
pub trait Host {
    /// Starts a command. The host reports its result later with [`Runtime::complete`].
    fn start(&mut self, handle: CmdHandle, cmd: &CmdValue);
    /// Stops a running command; its result, if any arrives, is dropped.
    fn cancel(&mut self, handle: CmdHandle);
}

/// A message for an instance.
#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub instance: InstanceId,
    pub action: u32,
    pub args: Vec<Value>,
}

/// An action that trapped. Its draft was thrown away and none of its commands started.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub instance: InstanceId,
    pub action: u32,
    pub trap: Trap,
}

/// A command the host is running.
#[derive(Debug, Clone)]
pub struct Running {
    pub handle: CmdHandle,
    pub instance: InstanceId,
    pub cmd: Rc<CmdValue>,
}

struct Instance {
    component: usize,
    state: Value,
    props: Value,
    last_events: Vec<Value>,
    last_commands: Vec<Value>,
}

/// The runtime, generic over its host.
pub struct Runtime<'p, H: Host> {
    program: &'p Program,
    pub host: H,
    instances: Vec<Instance>,
    queue: VecDeque<Envelope>,
    running: Vec<Running>,
    /// Commands named with the `queue` policy, waiting for their name to be free.
    waiting: Vec<(InstanceId, Rc<CmdValue>)>,
    next_handle: u64,
}

impl<'p, H: Host> Runtime<'p, H> {
    pub fn new(program: &'p Program, host: H) -> Self {
        Runtime {
            program,
            host,
            instances: Vec::new(),
            queue: VecDeque::new(),
            running: Vec::new(),
            waiting: Vec::new(),
            next_handle: 0,
        }
    }

    /// Mounts a component with the given props record, running its state initializers.
    pub fn mount(&mut self, component: usize, props: Value) -> Result<InstanceId, Trap> {
        let compiled = &self.program.components[component];
        let mut fields = Vec::new();
        for chunk in &compiled.state_inits {
            let mut env = Env::new(Value::record(vec![]), props.clone());
            fields.push(Machine::new(self.program).run(chunk, &mut env, vec![])?);
        }
        self.instances.push(Instance {
            component,
            state: Value::record(fields),
            props,
            last_events: Vec::new(),
            last_commands: Vec::new(),
        });
        Ok(self.instances.len() - 1)
    }

    /// Renders the instance's template against its current state and props.
    pub fn view(&self, id: InstanceId) -> Result<Vec<View>, ViewError> {
        let inst = &self.instances[id];
        let nodes = &self.program.components[inst.component].view;
        view::render(self.program, nodes, &inst.state, &inst.props)
    }

    pub fn state(&self, id: InstanceId) -> &Value {
        &self.instances[id].state
    }

    /// Replaces an instance's state directly (tests use this for `given state`).
    pub fn set_state(&mut self, id: InstanceId, state: Value) {
        self.instances[id].state = state;
    }

    pub fn props(&self, id: InstanceId) -> &Value {
        &self.instances[id].props
    }

    /// The events the instance's last action emitted.
    pub fn last_events(&self, id: InstanceId) -> &[Value] {
        &self.instances[id].last_events
    }

    /// The commands the instance's last action started, in order.
    pub fn last_commands(&self, id: InstanceId) -> &[Value] {
        &self.instances[id].last_commands
    }

    /// The instance's commands that are still running, in the order they started.
    pub fn pending(&self, id: InstanceId) -> Vec<Value> {
        self.running
            .iter()
            .filter(|r| r.instance == id)
            .map(|r| Value::Cmd(r.cmd.clone()))
            .collect()
    }

    /// Every running command.
    pub fn running(&self) -> &[Running] {
        &self.running
    }

    /// The most recently started running command with this name, if any.
    pub fn running_named(&self, id: InstanceId, name: &str) -> Option<CmdHandle> {
        self.running
            .iter()
            .rev()
            .find(|r| r.instance == id && r.cmd.name.as_deref() == Some(name))
            .map(|r| r.handle)
    }

    /// Queues a message behind those already waiting.
    pub fn dispatch(&mut self, envelope: Envelope) {
        self.queue.push_back(envelope);
    }

    /// Runs the oldest queued message to completion. Returns `None` when the queue is
    /// empty.
    pub fn step(&mut self) -> Option<Result<(), Fault>> {
        let env = self.queue.pop_front()?;
        let inst = &self.instances[env.instance];
        let result = Machine::new(self.program).run_action(
            inst.component,
            env.action as usize,
            &inst.state,
            &inst.props,
            env.args,
        );
        let commit = match result {
            Ok(c) => c,
            Err(trap) => {
                return Some(Err(Fault {
                    instance: env.instance,
                    action: env.action,
                    trap,
                }));
            }
        };
        let inst = &mut self.instances[env.instance];
        inst.state = commit.state;
        inst.last_events = commit.events;
        inst.last_commands = commit
            .cmd_ops
            .iter()
            .filter_map(|op| match op {
                CmdOp::Start(c) => Some(Value::Cmd(c.clone())),
                CmdOp::Cancel(_) => None,
            })
            .collect();
        for op in commit.cmd_ops {
            match op {
                CmdOp::Start(cmd) => self.issue(env.instance, cmd),
                CmdOp::Cancel(name) => self.cancel_named(env.instance, &name),
            }
        }
        Some(Ok(()))
    }

    /// Runs messages until the queue is empty, stopping at the first fault.
    pub fn drain(&mut self) -> Result<(), Fault> {
        while let Some(r) = self.step() {
            r?;
        }
        Ok(())
    }

    /// Reports a command's result. Queues its target message, if it has one, and starts
    /// the next command waiting for its name. Returns false if the command is no longer
    /// running (it finished or was cancelled), in which case the result is dropped.
    pub fn complete(&mut self, handle: CmdHandle, result: Value) -> bool {
        let Some(i) = self.running.iter().position(|r| r.handle == handle) else {
            return false;
        };
        let done = self.running.remove(i);
        if let Some(target) = &done.cmd.target {
            let mut args = target.args.clone();
            if done.cmd.pass_result {
                args.push(result);
            }
            self.dispatch(Envelope {
                instance: done.instance,
                action: target.action,
                args,
            });
        }
        if let Some(name) = &done.cmd.name {
            self.start_waiting(done.instance, name);
        }
        true
    }

    fn issue(&mut self, instance: InstanceId, cmd: Rc<CmdValue>) {
        let Some(name) = cmd.name.clone() else {
            self.start(instance, cmd);
            return;
        };
        let busy = self.running_named(instance, &name).is_some();
        match cmd.policy {
            Policy::Latest => {
                self.cancel_running(instance, &name);
                self.start(instance, cmd);
            }
            Policy::First if busy => {}
            Policy::Queue if busy => self.waiting.push((instance, cmd)),
            Policy::First | Policy::Queue => self.start(instance, cmd),
        }
    }

    fn start(&mut self, instance: InstanceId, cmd: Rc<CmdValue>) {
        let handle = CmdHandle(self.next_handle);
        self.next_handle += 1;
        self.running.push(Running {
            handle,
            instance,
            cmd: cmd.clone(),
        });
        self.host.start(handle, &cmd);
    }

    fn start_waiting(&mut self, instance: InstanceId, name: &str) {
        if self.running_named(instance, name).is_some() {
            return;
        }
        if let Some(i) = self
            .waiting
            .iter()
            .position(|(id, c)| *id == instance && c.name.as_deref() == Some(name))
        {
            let (_, cmd) = self.waiting.remove(i);
            self.start(instance, cmd);
        }
    }

    fn cancel_running(&mut self, instance: InstanceId, name: &str) {
        let (gone, kept): (Vec<Running>, Vec<Running>) = std::mem::take(&mut self.running)
            .into_iter()
            .partition(|r| r.instance == instance && r.cmd.name.as_deref() == Some(name));
        self.running = kept;
        for r in gone {
            self.host.cancel(r.handle);
        }
    }

    /// `cancel name`: stops the running command and drops any waiting behind it.
    fn cancel_named(&mut self, instance: InstanceId, name: &str) {
        self.cancel_running(instance, name);
        self.waiting
            .retain(|(id, c)| !(*id == instance && c.name.as_deref() == Some(name)));
    }
}
