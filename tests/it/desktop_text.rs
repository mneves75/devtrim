//! No hosted job builds the Desktop companion: it is an excluded workspace on
//! a Git dependency. Its own test that no screen draws a hostile name raw
//! (`no_screen_draws_a_hostile_name_raw` in `desktop/src/main.rs`) therefore
//! runs only on a maintainer's machine. This one reads the views' source, so
//! the root test gate still fails when a text element bypasses the escape.

const VIEWS: &str = include_str!("../../desktop/src/views.rs");

/// The toolkit lays text out with bidirectional reordering and breaks at a
/// newline, so a scanned name drawn raw can show a confirmation row other than
/// the target it stands for. The views shadow the toolkit's `text` with one
/// that escapes first; importing the raw one, or calling it by path, would put
/// a name on screen unescaped.
#[test]
fn desktop_views_draw_text_only_through_the_escape() {
    let words = |text: &'static str| {
        text.split(|character: char| !(character.is_alphanumeric() || character == '_'))
    };
    let imports: Vec<&str> = VIEWS
        .split("\nuse rune")
        .skip(1)
        .filter_map(|rest| rest.split(';').next())
        .collect();
    assert!(!imports.is_empty(), "views.rs must import from rune");
    assert!(
        !imports.iter().any(|import| import.contains('*')
            || import.starts_with(" as")
            || words(import).any(|name| name == "text")),
        "views.rs must not import rune's raw `text`: {imports:?}"
    );

    let unescaped: Vec<&str> = VIEWS
        .split("rune::text")
        .skip(1)
        .filter(|call| {
            !call.starts_with("(shown(") && !call.starts_with("(devtrim::engine::display_block(")
        })
        .filter_map(|call| call.lines().next())
        .collect();
    assert!(
        unescaped.is_empty(),
        "PV desktop/escape-text: text drawn without the escape: {unescaped:?}"
    );

    let escape = "fn shown(value: &str) -> String {\n    devtrim::engine::display_text(value)\n}";
    assert!(
        VIEWS.contains(escape),
        "PV desktop/escape-shown: `shown` must be the engine's escape and nothing else"
    );
}
