use gpui::{px, rgb, svg, IntoElement, Styled};

pub fn icon(name: &str, size: f32, color: u32) -> impl IntoElement {
    svg()
        .data(svg_for(name).as_bytes())
        .size(px(size))
        .text_color(rgb(color))
}

fn svg_for(name: &str) -> String {
    let body = match name {
        "open" => r#"<path d="M3 7h6l2 2h10v10H3z"/>"#,
        "prev" => r#"<path d="M14 5 8 12l6 7"/>"#,
        "next" => r#"<path d="M10 5l6 7-6 7"/>"#,
        "zoom-out" => r#"<circle cx="10" cy="10" r="6"/><path d="M14.2 14.2 20 20M7 10h6"/>"#,
        "zoom-in" => r#"<circle cx="10" cy="10" r="6"/><path d="M14.2 14.2 20 20M7 10h6M10 7v6"/>"#,
        "rotate-left" => r#"<path d="M3 12a9 9 0 1 0 9-9c-2.52 0-4.93 1-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#,
        "rotate-right" => r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>"#,
        "fit" => r#"<path d="M4 9V4h5M15 4h5v5M4 15v5h5M15 20h5v-5"/>"#,
        "compare" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 4a8 8 0 0 1 0 16z" fill="currentColor" stroke="none"/>"#,
        "undo" => r#"<path d="M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#,
        "redo" => r#"<path d="M15 14l5-5-5-5M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/>"#,
        "save" => r#"<path d="M5 4h11l4 4v12H5z"/><path d="M8 4v6h8V4M8 20v-6h8v6"/>"#,
        "save-as" => r#"<path d="M4 4h8l4 4v11H4z"/><path d="M7 4v5h6V4"/><circle cx="18.5" cy="17.5" r="4.3"/><path d="M18.5 15.6v3.8M16.6 17.5h3.8"/>"#,
        "close" | "cancel" => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
        "check" => r#"<path d="M5 13l5 5 9-12"/>"#,
        "edit" => r#"<path d="M12 4H7a3 3 0 0 0-3 3v10a3 3 0 0 0 3 3h10a3 3 0 0 0 3-3v-5"/><path d="M12.3 13.9 19.5 6.7 17.3 4.5 10.1 11.7z" fill="currentColor" stroke="none"/><path d="M10.1 11.7 12.3 13.9 8.4 15.6z" fill="currentColor" stroke="none"/>"#,
        "book" => r#"<path d="M12 6.5C9.5 4.6 6 4.4 3 5.2v13.2c3-.8 6.5-.6 9 1.3 2.5-1.9 6-2.1 9-1.3V5.2c-3-.8-6.5-.6-9 1.3v13.2"/>"#,
        "film" => r#"<rect x="4" y="3" width="16" height="18" rx="2"/><path d="M8 3v18M16 3v18"/><rect x="5.1" y="5.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="17.1" y="5.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="5.1" y="9.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="17.1" y="9.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="5.1" y="13.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="17.1" y="13.6" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="5.1" y="17.1" width="1.8" height="1.8" fill="currentColor" stroke="none"/><rect x="17.1" y="17.1" width="1.8" height="1.8" fill="currentColor" stroke="none"/>"#,
        "collage" => r#"<rect x="3" y="3" width="8" height="11" rx="1.5"/><rect x="13" y="3" width="8" height="6" rx="1.5"/><rect x="13" y="11" width="8" height="10" rx="1.5"/><rect x="3" y="16" width="8" height="5" rx="1.5"/>"#,
        "multi" => r#"<rect x="3" y="5" width="8" height="14" rx="1.8"/><rect x="13" y="5" width="8" height="14" rx="1.8"/>"#,
        "more" => r#"<circle cx="5.5" cy="12" r="1.7" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.7" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.7" fill="currentColor" stroke="none"/>"#,
        "settings" => r#"<circle cx="12" cy="12" r="6.2"/><circle cx="12" cy="12" r="2.4"/><path d="M12 2.4v2.4M12 19.2v2.4M2.4 12h2.4M19.2 12h2.4M5.2 5.2l1.7 1.7M17.1 17.1l1.7 1.7M18.8 5.2l-1.7 1.7M6.9 17.1 5.2 18.8"/>"#,
        "info" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><circle cx="12" cy="7.6" r="1.1" fill="currentColor" stroke="none"/>"#,
        "text" => r#"<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/><path d="M8 9h8M8 12h8M8 15h5"/>"#,
        "crop" => r#"<path d="M6 2v14a2 2 0 0 0 2 2h14M18 22V8a2 2 0 0 0-2-2H2"/>"#,
        "resize" => r#"<path d="M12 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-6M4 12h8v8"/><path d="M14.5 9.5 20 4M15 4h5v5"/>"#,
        "sliders" => r#"<path d="M3 6h2.6M10.4 6H21M3 12h10.6M18.4 12H21M3 18h5.1M13 18h8"/><circle cx="8" cy="6" r="2.4"/><circle cx="16" cy="12" r="2.4"/><circle cx="10.5" cy="18" r="2.4"/>"#,
        "filters" => r#"<circle cx="12" cy="8.6" r="5"/><circle cx="8.3" cy="15.2" r="5"/><circle cx="15.7" cy="15.2" r="5"/>"#,
        "reset" => r#"<path d="M4 12a8 8 0 1 0 2.6-5.9L4 8.5M4 4v4.5h4.5"/>"#,
        "effects" => r#"<path d="M10 6.5c.4 3.4 2.1 5.1 5.5 5.5-3.4.4-5.1 2.1-5.5 5.5-.4-3.4-2.1-5.1-5.5-5.5 3.4-.4 5.1-2.1 5.5-5.5z"/><path d="M18.5 2.2c.2 1.5.9 2.2 2.4 2.4-1.5.2-2.2.9-2.4 2.4-.2-1.5-.9-2.2-2.4-2.4 1.5-.2 2.2-.9 2.4-2.4z"/>"#,
        "lens" => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5.4"/><circle cx="12" cy="12" r="1.7" fill="currentColor" stroke="none"/><path d="M16.8 7.4a7.2 7.2 0 0 1 1.4 2.6"/>"#,
        "flip-h" => r#"<path d="M3 6 9.5 12 3 18zM21 6 14.5 12 21 18z"/><path d="M12 2v2M12 8v2M12 14v2M12 20v2"/>"#,
        "flip-v" => r#"<path d="M6 3 12 9.5 18 3zM6 21 12 14.5 18 21z"/><path d="M2 12h2M8 12h2M14 12h2M20 12h2"/>"#,
        "aspect-free" => r#"<rect x="4" y="6" width="16" height="12" rx="1.2"/><rect x="2.5" y="4.5" width="3" height="3" fill="currentColor" stroke="none"/><rect x="18.5" y="4.5" width="3" height="3" fill="currentColor" stroke="none"/><rect x="2.5" y="16.5" width="3" height="3" fill="currentColor" stroke="none"/><rect x="18.5" y="16.5" width="3" height="3" fill="currentColor" stroke="none"/>"#,
        "aspect-1-1" => r#"<rect x="4.5" y="4.5" width="15" height="15" rx="1.2"/>"#,
        "aspect-4-3" => r#"<rect x="2" y="4.5" width="20" height="15" rx="1.2"/>"#,
        "aspect-16-9" => r#"<rect x="1" y="5.8" width="22" height="12.4" rx="1.2"/>"#,
        "aspect-3-4" => r#"<rect x="4.5" y="2" width="15" height="20" rx="1.2"/>"#,
        "copy" => r#"<rect x="4" y="9" width="11" height="11"/><path d="M9 9V4h11v11h-5"/>"#,
        "paste" => r#"<rect x="5" y="5" width="14" height="16"/><rect x="9" y="3" width="6" height="4" fill="currentColor" stroke="none"/><path d="M8.5 12h7M8.5 16h5"/>"#,
        "wallpaper" => r#"<rect x="3" y="4" width="18" height="12"/><path d="M12 16v4M8 20h8M6 13l4-4.5 3 3.5 2-2 3 3"/>"#,
        "trash" => r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/>"#,
        "export-batch" => r#"<path d="M4 14v6h16v-6M12 16V4M7.5 8.5 12 4l4.5 4.5"/>"#,
        "rename-batch" => r#"<rect x="3" y="7" width="18" height="10"/><path d="M8 10v4M6.3 10h3.4M6.3 14h3.4M12.5 12H18"/>"#,
        "folder-batch" => r#"<path d="M3 7h6l2 2h10v10H3z"/><path d="M8 14h8"/>"#,
        "theme" => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17z" fill="currentColor" stroke="none"/>"#,
        "sharpen" => r#"<path d="M12 4 21 19H3z"/><path d="M12 4 21 19H12z" fill="currentColor" stroke="none"/>"#,
        "page" => r#"<rect x="6" y="3" width="12" height="18" rx="1.8"/>"#,
        "fit-height" => r#"<path d="M4 3.5h16M4 20.5h16"/><rect x="8" y="6.5" width="8" height="11" rx="1.4"/>"#,
        "fit-width" => r#"<path d="M3.5 4v16M20.5 4v16"/><rect x="6.5" y="8" width="11" height="8" rx="1.4"/>"#,
        "dir-rtl" => r#"<path d="M4 12h16M10 6 4 12l6 6"/>"#,
        "dir-ltr" => r#"<path d="M4 12h16M14 6l6 6-6 6"/>"#,
        "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "minus" => r#"<path d="M5 12h14"/>"#,
        "frame" => r#"<rect x="3" y="3" width="18" height="18" rx="5"/><rect x="7.5" y="7.5" width="9" height="9" rx="2"/>"#,
        "play" => r#"<path d="M8 5l11 7-11 7z" fill="currentColor" stroke="none"/>"#,
        "pause" => r#"<path d="M7 5h3.6v14H7zM13.4 5H17v14h-3.6z" fill="currentColor" stroke="none"/>"#,
        "swap" => r#"<path d="M4 8h16M16 4l4 4-4 4M20 16H4M8 12l-4 4 4 4"/>"#,
        "shuffle" => r#"<path d="M3 7h4c6 0 4 10 10 10h3M17 14l3 3-3 3M3 17h4c2 0 3-1 4-2.5M13 9.5C14 8 15 7 17 7h3M17 4l3 3-3 3"/>"#,
        "front" => r#"<rect x="4" y="4" width="11" height="11" rx="1.5"/><rect x="9" y="9" width="11" height="11" rx="1.5" fill="currentColor" stroke="none"/>"#,
        "link" => r#"<g transform="translate(12 12) rotate(-45)"><rect x="-10" y="-3.4" width="10.4" height="6.8" rx="3.4"/><rect x="-0.4" y="-3.4" width="10.4" height="6.8" rx="3.4"/></g>"#,
        "link-off" => r#"<g transform="translate(12 12) rotate(-45)"><rect x="-12.6" y="-3.4" width="10.4" height="6.8" rx="3.4"/><rect x="2.2" y="-3.4" width="10.4" height="6.8" rx="3.4"/></g><path d="M4 20 20 4"/>"#,
        "split-h" => r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M12 5v14"/>"#,
        "split-v" => r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M3.5 12h17"/>"#,
        "min" => r#"<path d="M7 12h10"/>"#,
        "max" => r#"<rect x="7" y="7" width="10" height="10"/>"#,
        "restore" => r#"<path d="M9 7h8v8"/><rect x="7" y="9" width="8" height="8"/>"#,
        "cap-close" => r#"<path d="M5 5l14 14M19 5 5 19"/>"#,
        _ => r#"<circle cx="12" cy="12" r="8"/>"#,
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_icons_are_svg() {
        for name in ["open", "edit", "settings", "save", "crop", "lens"] {
            let svg = svg_for(name);
            assert!(svg.contains("<svg"));
            assert!(svg.contains("viewBox"));
        }
    }
}
