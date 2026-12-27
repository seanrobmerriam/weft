//! The element tree that styles and layout work on.

/// Identifies a node in a [`Tree`].
pub type NodeId = usize;

/// A style scope: the document, or one component instance's template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScopeId(pub usize);

impl ScopeId {
    /// The document's own scope, which exists in every tree.
    pub const DOCUMENT: ScopeId = ScopeId(0);
}

#[derive(Debug, Clone)]
pub struct Element {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    /// Other attributes, as text. `part` names a part the element exposes.
    pub attrs: Vec<(String, String)>,
    /// The scope whose template created this element.
    pub scope: ScopeId,
    /// For a component's host box, the scope of the component's own template.
    pub hosts: Option<ScopeId>,
    /// Interaction states that are on, such as `hover` or `checked`.
    pub states: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum NodeKind {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// An arena of element and text nodes with their style scopes.
#[derive(Debug, Clone)]
pub struct Tree {
    nodes: Vec<Node>,
    /// Each scope's host box; the document scope has none.
    scope_hosts: Vec<Option<NodeId>>,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    pub fn new() -> Self {
        Tree {
            nodes: Vec::new(),
            scope_hosts: vec![None],
        }
    }

    /// Adds an element created by `scope`'s template.
    pub fn element(&mut self, parent: Option<NodeId>, tag: &str, scope: ScopeId) -> NodeId {
        self.push(
            parent,
            NodeKind::Element(Element {
                tag: tag.to_string(),
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
                scope,
                hosts: None,
                states: Vec::new(),
            }),
        )
    }

    /// Adds a text node.
    pub fn text(&mut self, parent: NodeId, text: &str) -> NodeId {
        self.push(Some(parent), NodeKind::Text(text.to_string()))
    }

    fn push(&mut self, parent: Option<NodeId>, kind: NodeKind) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Node {
            kind,
            parent,
            children: Vec::new(),
        });
        if let Some(p) = parent {
            self.nodes[p].children.push(id);
        }
        id
    }

    /// Makes `host` the host box of a new scope, for a component instance's template.
    pub fn new_scope(&mut self, host: NodeId) -> ScopeId {
        let scope = ScopeId(self.scope_hosts.len());
        self.scope_hosts.push(Some(host));
        if let NodeKind::Element(e) = &mut self.nodes[host].kind {
            e.hosts = Some(scope);
        }
        scope
    }

    pub fn set_id(&mut self, node: NodeId, id: &str) {
        self.el_mut(node).id = Some(id.to_string());
    }

    pub fn add_class(&mut self, node: NodeId, class: &str) {
        let e = self.el_mut(node);
        if !e.classes.iter().any(|c| c == class) {
            e.classes.push(class.to_string());
        }
    }

    pub fn set_attr(&mut self, node: NodeId, name: &str, value: &str) {
        let e = self.el_mut(node);
        e.attrs.retain(|(n, _)| n != name);
        e.attrs.push((name.to_string(), value.to_string()));
    }

    pub fn set_state(&mut self, node: NodeId, state: &str) {
        self.el_mut(node).states.push(state.to_string());
    }

    fn el_mut(&mut self, node: NodeId) -> &mut Element {
        match &mut self.nodes[node].kind {
            NodeKind::Element(e) => e,
            NodeKind::Text(_) => panic!("node {node} is text, not an element"),
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn element_data(&self, id: NodeId) -> Option<&Element> {
        match &self.nodes[id].kind {
            NodeKind::Element(e) => Some(e),
            NodeKind::Text(_) => None,
        }
    }

    pub fn tag(&self, id: NodeId) -> Option<&str> {
        self.element_data(id).map(|e| e.tag.as_str())
    }

    pub fn text_of(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].kind {
            NodeKind::Text(t) => Some(t),
            NodeKind::Element(_) => None,
        }
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id].children
    }

    /// The host box of a scope.
    pub fn host(&self, scope: ScopeId) -> Option<NodeId> {
        self.scope_hosts.get(scope.0).copied().flatten()
    }

    /// Every element, in document order of creation.
    pub fn elements(&self) -> impl Iterator<Item = NodeId> + '_ {
        (0..self.nodes.len()).filter(|&i| matches!(self.nodes[i].kind, NodeKind::Element(_)))
    }

    /// Element children of the element's parent.
    pub(crate) fn element_siblings(&self, id: NodeId) -> Vec<NodeId> {
        match self.nodes[id].parent {
            Some(p) => self.nodes[p]
                .children
                .iter()
                .copied()
                .filter(|&c| self.element_data(c).is_some())
                .collect(),
            None => vec![id],
        }
    }
}
