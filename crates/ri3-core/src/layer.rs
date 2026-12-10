//! Names of layer surfaces that `ri3` and its own programs share.

/// Before the output's name in the namespace of a bar.
const BAR: &str = "ri3-status@";

/// The namespace of the bar on `output`. It names the output, because
/// `ri3-status` hears of a new output over IPC, maybe before Wayland told
/// it the output's name; the surface then asks for no output.
pub fn bar_namespace(output: &str) -> String {
    format!("{BAR}{output}")
}

/// The output a bar with this namespace belongs on; `None` for other
/// surfaces.
pub fn bar_output(namespace: &str) -> Option<&str> {
    namespace.strip_prefix(BAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_names_its_output() {
        assert_eq!(bar_output(&bar_namespace("DP-1")), Some("DP-1"));
        assert_eq!(bar_output("ri3-status"), None);
        assert_eq!(bar_output("waybar"), None);
    }
}
