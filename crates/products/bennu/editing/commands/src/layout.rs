//! Code laid out to be read: a line longer than the editor shows comfortably breaks its builder and stream chains, one step
//! per line (`OrderFilter.builder()` / `.state(…)` / `.build()`), the way a formatter would — the ghost text is read before it
//! is written, and a call of two hundred characters on one line is not read.

/// Lines longer than this are broken.
pub const WIDTH: usize = 100;
/// One more level of a chain, relative to the line it starts on.
const CONTINUATION: &str = "        ";

/// `code` with every line longer than [`WIDTH`] broken at the steps of its builder and stream chains; shorter lines, and
/// lines with no such chain, as they are.
pub fn layout(code: &str) -> String {
    code.split('\n').map(|l| if l.chars().count() > WIDTH { break_chains(l) } else { l.to_string() }).collect::<Vec<_>>().join("\n")
}

/// The calls that open a chain worth one step per line.
const OPENERS: &[&str] = &[".builder()", ".stream()", ".toBuilder()"];

fn break_chains(line: &str) -> String {
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut depth = 0usize;
    // the depth each open chain's steps are at
    let mut chains: Vec<usize> = Vec::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                while chains.last().is_some_and(|d| *d > depth) {
                    chains.pop();
                }
            }
            // the chain's expression ended: an argument after it, or the statement
            ',' | ';' => {
                while chains.last().is_some_and(|d| *d >= depth) {
                    chains.pop();
                }
            }
            '.' => {
                let rest: String = chars[i..].iter().collect();
                if chains.last() == Some(&depth) && is_call_step(&rest) {
                    out.push('\n');
                    out.push_str(&indent);
                    out.push_str(&CONTINUATION.repeat(chains.len()));
                } else if OPENERS.iter().any(|o| rest.starts_with(o)) {
                    chains.push(depth);
                }
            }
            _ => {}
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Whether `rest` starts with `.name(`.
fn is_call_step(rest: &str) -> bool {
    let name: String = rest[1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    !name.is_empty() && rest[1 + name.len()..].starts_with('(')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_builder_goes_one_setter_per_line() {
        let code = "List<Order> orders = orderService.search(OrderFilter.builder().state(exact(OrderState.DRAFT)).customer(\"Rossi (Roma)\").build(), Pageable.unpaged());";
        assert_eq!(
            layout(code),
            "List<Order> orders = orderService.search(OrderFilter.builder()\n        .state(exact(OrderState.DRAFT))\n        .customer(\"Rossi (Roma)\")\n        .build(), Pageable.unpaged());"
        );
    }

    #[test]
    fn short_lines_and_lines_without_chains_stay() {
        assert_eq!(layout("orderService.search(OrderFilter.builder().build());"), "orderService.search(OrderFilter.builder().build());");
        let long = format!("call({})", "x, ".repeat(40));
        assert_eq!(layout(&long), long);
    }

    #[test]
    fn a_stream_inside_an_indented_line() {
        let code = "    long n = orders.stream().filter(o -> o.getState() == OrderState.DRAFT).map(Order::getCustomer).distinct().count();";
        assert_eq!(layout(code), "    long n = orders.stream()\n            .filter(o -> o.getState() == OrderState.DRAFT)\n            .map(Order::getCustomer)\n            .distinct()\n            .count();");
    }
}
