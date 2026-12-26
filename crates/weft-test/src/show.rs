//! Shows values the way they are written in Weft, for test failure messages.

use weft_script::{Value, show_duration};
use weft_types::hir::{Component, Module, Policy, Type};

pub fn show(v: &Value, ty: &Type, module: &Module, comp: &Component) -> String {
    let show_all = |items: &[Value], t: &Type| -> Vec<String> {
        items.iter().map(|i| show(i, t, module, comp)).collect()
    };
    match (v, ty) {
        (Value::List(items), Type::List(t)) => format!("[{}]", show_all(items, t).join(", ")),
        (Value::List(items), _) => format!("[{}]", show_all(items, &Type::Unknown).join(", ")),
        (Value::Record(fields), Type::Record(ft)) => {
            let parts: Vec<String> = fields
                .iter()
                .zip(ft)
                .map(|(f, (n, t))| format!("{n}: {}", show(f, t, module, comp)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
        (Value::Ctor(v, args), Type::Union(u, _)) => {
            let var = &module.unions[*u].variants[*v as usize];
            if args.is_empty() {
                var.name.clone()
            } else {
                let parts: Vec<String> = args
                    .iter()
                    .zip(&var.fields)
                    .map(|(a, t)| show(a, t, module, comp))
                    .collect();
                format!("{}({})", var.name, parts.join(", "))
            }
        }
        (Value::Ctor(v, args), Type::Result(t, e)) => {
            let (name, inner) = if *v == 0 { ("ok", t) } else { ("err", e) };
            let shown = args
                .first()
                .map(|a| show(a, inner, module, comp))
                .unwrap_or_default();
            format!("{name}({shown})")
        }
        (Value::Cmd(c), _) => {
            let mut s = format!("{}.{}", c.module, c.op);
            if !c.type_args.is_empty() {
                s.push_str(&format!("<{}>", c.type_args.join(", ")));
            }
            let args: Vec<String> = c.args.iter().map(plain).collect();
            s.push_str(&format!("({})", args.join(", ")));
            if let Some(t) = &c.target {
                let action = &comp.actions[t.action as usize];
                s.push_str(&format!(" -> {}", action.name));
                if !t.args.is_empty() {
                    let args: Vec<String> = t
                        .args
                        .iter()
                        .zip(&action.params)
                        .map(|(a, (_, pt))| show(a, pt, module, comp))
                        .collect();
                    s.push_str(&format!("({})", args.join(", ")));
                }
            }
            if let Some(n) = &c.name {
                s.push_str(&format!(" as {n}"));
                match c.policy {
                    Policy::Latest => {}
                    Policy::First => s.push_str(" first"),
                    Policy::Queue => s.push_str(" queue"),
                }
            }
            s
        }
        (other, _) => plain(other),
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::Duration(ms) => show_duration(*ms),
        other => other.to_string(),
    }
}
