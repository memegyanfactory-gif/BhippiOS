//! The screen as text: what Android's accessibility dump says is on it,
//! cut down to what an agent needs to find and press things. Reading this
//! costs far less than a screenshot.

/// One thing on the screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiNode {
    /// The short class name ("Button", "TextView").
    pub class: String,
    pub text: String,
    /// The accessibility label, when there is no text.
    pub label: String,
    /// The resource id's last part ("search_box").
    pub id: String,
    /// Left, top, right, bottom in device pixels.
    pub bounds: (i32, i32, i32, i32),
    pub clickable: bool,
    pub scrollable: bool,
    pub checked: bool,
    pub focused: bool,
    pub password: bool,
    pub enabled: bool,
}

impl UiNode {
    pub fn centre(&self) -> (i32, i32) {
        let (l, t, r, b) = self.bounds;
        ((l + r) / 2, (t + b) / 2)
    }

    /// Worth a line: it says something or can be acted on.
    fn matters(&self) -> bool {
        let (l, t, r, b) = self.bounds;
        let on_screen = r > l && b > t;
        let says = !self.text.is_empty() || !self.label.is_empty();
        on_screen && (says || self.clickable || self.scrollable || self.focused)
    }
}

/// The most lines [`render`] gives.
pub const MAX_LINES: usize = 150;

/// Parses `uiautomator dump` output, keeping the nodes worth a line, in
/// screen order.
pub fn parse_dump(xml: &str) -> Vec<UiNode> {
    let mut nodes = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<node ") {
        rest = &rest[at + 6..];
        let end = rest.find('>').unwrap_or(rest.len());
        let node = parse_node(&rest[..end]);
        rest = &rest[end..];
        if node.matters() {
            nodes.push(node);
        }
    }
    nodes
}

fn parse_node(attrs: &str) -> UiNode {
    let mut node = UiNode::default();
    let mut rest = attrs;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].trim().rsplit(' ').next().unwrap_or_default();
        let value_start = eq + 2;
        let Some(len) = rest[value_start..].find('"') else { break };
        let value = unescape(&rest[value_start..value_start + len]);
        rest = &rest[value_start + len + 1..];
        let yes = value == "true";
        match key {
            "class" => node.class = value.rsplit('.').next().unwrap_or_default().to_string(),
            "text" => node.text = value,
            "content-desc" => node.label = value,
            "resource-id" => node.id = value.rsplit('/').next().unwrap_or_default().to_string(),
            "bounds" => node.bounds = parse_bounds(&value).unwrap_or_default(),
            "clickable" => node.clickable = yes,
            "scrollable" => node.scrollable = yes,
            "checked" => node.checked = yes,
            "focused" => node.focused = yes,
            "password" => node.password = yes,
            "enabled" => node.enabled = yes,
            _ => {}
        }
    }
    // What is typed into a password box is never passed on.
    if node.password {
        node.text.clear();
    }
    node
}

/// `[0,66][1080,2400]`.
fn parse_bounds(text: &str) -> Option<(i32, i32, i32, i32)> {
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|part| !part.is_empty())
        .map(str::parse::<i32>);
    let mut next = || numbers.next()?.ok();
    Some((next()?, next()?, next()?, next()?))
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|&end| end <= 8) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|n| n.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(if c == '\n' || c == '\r' { ' ' } else { c });
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One line per node: `[3] Button "Sign in" @540,1200 clickable`. The
/// number is the ref to tap by; the point is the node's middle, times
/// `scale` (so it is in the same pixels as the agent's screenshots).
pub fn render(nodes: &[UiNode], scale: f32) -> String {
    if nodes.is_empty() {
        return "Nothing readable is on the screen.".into();
    }
    let mut lines: Vec<String> = Vec::new();
    for (index, node) in nodes.iter().take(MAX_LINES).enumerate() {
        let said = if node.text.is_empty() { &node.label } else { &node.text };
        let mut said: String = said.chars().take(80).collect();
        if said.chars().count() == 80 {
            said.push('…');
        }
        let (x, y) = node.centre();
        let (x, y) = ((x as f32 * scale).round() as i32, (y as f32 * scale).round() as i32);
        let mut line = format!("[{}] {}", index + 1, node.class);
        if !said.is_empty() {
            line.push_str(&format!(" \"{said}\""));
        } else if !node.id.is_empty() {
            line.push_str(&format!(" #{}", node.id));
        }
        line.push_str(&format!(" @{x},{y}"));
        for (on, word) in [
            (node.clickable, "clickable"),
            (node.scrollable, "scrollable"),
            (node.checked, "checked"),
            (node.focused, "focused"),
            (node.password, "password"),
            (!node.enabled, "disabled"),
        ] {
            if on {
                line.push(' ');
                line.push_str(word);
            }
        }
        lines.push(line);
    }
    if nodes.len() > MAX_LINES {
        lines.push(format!("… and {} more.", nodes.len() - MAX_LINES));
    }
    lines.join("\n")
}
