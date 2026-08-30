use figlet_rs::FIGfont;
use owo_colors::OwoColorize;

const ORANGE: (u8, u8, u8) = (249, 115, 22);

/// Render the "NETSTATE" ASCII art logo using the bundled ANSI Shadow font.
/// Falls back to the figlet standard font if the asset is missing or corrupt.
pub fn render_logo() -> String {
    static ANSI_SHADOW: &str = include_str!("assets/ansi_shadow.flf");

    let font = if !ANSI_SHADOW.trim().is_empty() {
        FIGfont::from_content(ANSI_SHADOW).unwrap_or_else(|_| {
            FIGfont::standard().expect("bundled figlet standard font missing")
        })
    } else {
        FIGfont::standard().expect("bundled figlet standard font missing")
    };

    font.convert("NETSTATE")
        .expect("failed to render banner text")
        .to_string()
        .truecolor(ORANGE.0, ORANGE.1, ORANGE.2)
        .to_string()
}
