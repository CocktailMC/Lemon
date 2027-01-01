// Paths from the Cocktail Lemon Studio interface.
pub fn path(name: &str) -> &'static str {
    match name {
        "down" => "M5 9l7 7 7-7",
        "play" => "M5 3v18l15-9z",
        "arrow" => "M3 12h17m-7-7 7 7-7 7",
        "back" => "M21 12H4m7-7-7 7 7 7",
        "ne" => "M4 20 20 4M5 4h15v15",
        "return" => "M21 4v11H4m6-6-6 6 6 6",
        "cube" => "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10",
        "folder" => "M2 5h7l2 2h11v13H2zM2 10h20",
        "sliders" => {
            "M2 6h5m4 0h11M2 12h11m4 0h5M2 18h4m4 0h12 M7 4h4v4H7zM13 10h4v4h-4zM6 16h4v4H6z"
        }
        "bell" => "M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20q2 3 4 0M12 3V1",
        "mod" => {
            "M3 3h6v2a2.5 2.5 0 0 0 5 0V3h6v6h-1a2.5 2.5 0 0 0 0 5h1v6h-6v-1a2.5 2.5 0 0 0-5 0v1H3v-6h2a2.5 2.5 0 0 0 0-5H3z"
        }
        "chip" => {
            "M5 5h14v14H5z M9 9h6v6H9z M2 8h3M2 12h3M2 16h3M19 8h3M19 12h3M19 16h3M8 2v3M12 2v3M16 2v3M8 19v3M12 19v3M16 19v3"
        }
        "coffee" => {
            "M3 8h14v6a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5z M17 10h2a3 3 0 0 1 0 6h-2M6 2v2M10 2v2M14 2v2M2 22h17"
        }
        "ram" => "M2 5h20v13H2zM5 9v4M9 9v4M13 9v4M17 9v4M5 18v2M9 18v2M15 18v2M19 18v2",
        "time" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l4 2",
        "tick" => "M4 12l5 5L20 6",
        "close" => "M4 4l16 16M4 20 20 4",
        "expand" => "M4 10V4h6M14 4h6v6M20 14v6h-6M10 20H4v-6",
        "settings" => {
            "M9.3 2h5.4l.5 2.4 2.1 1.2 2.3-.7 2.5 4.5-1.8 1.7v2l1.8 1.7-2.5 4.3-2.3-.7-2.1 1.2-.5 2.4H9.3l-.5-2.4-2.1-1.2-2.3.7-2.5-4.3L3.7 13v-2L1.9 9.4l2.5-4.5 2.3.7 2.1-1.2z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"
        }
        "import" => "M12 2v13m-5-5 5 5 5-5M3 15v6h18v-6",
        "add" => "M3 12h18M12 3v18",
        "favorite" => "M12 2 15 8.5 22 9.4l-5.1 5 1.2 7-6.1-3.35-6.1 3.35 1.2-7L2 9.4 9 8.5Z",
        "search" => "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0M16 16l5 5",
        "sort" => "M7 20V4M3 8l4-4 4 4m6-4v16m-4-4 4 4 4-4",
        "funnel" => "M3 5h18M6 12h12M9 19h6",
        "grid" => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
        "list" => "M8 5h13M8 12h13M8 19h13M3 5h.4M3 12h.4M3 19h.4",
        "edit" => "M4 16 17 3l4 4-13 13-5 1zm11-11 4 4",
        "copy" => "M8 8h13v13H8zM4 16H3V3h13v1",
        "export" => "M12 16V3M6 9l6-6 6 6M3 15v6h18v-6",
        "delete" => "M3 6h18M6 6l1 15h10l1-15M9 6V3h6v3M10 10v7m4-7v7",
        "reset" => "M3 4v6h6M3 10a9 9 0 1 1 1 7",
        "info" => "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 0 1 19 0M12 11v6M12 7v.5",
        "right" => "M9 5l7 7-7 7",
        "checkring" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12l3 3 5-6",
        "sheet" => "M5 2h9l5 5v15H5ZM14 2v6h5M9 12h6M9 16h6",
        _ => unreachable!("unknown icon {name}"),
    }
}

pub fn glyph(name: &str) -> &'static str {
    match name {
        "layers" => {
            "M3 9L16 2l13 7-13 7ZM3 16l4-2.2 9 4.9 9-4.9 4 2.2-13 7ZM3 23l4-2.2 9 4.9 9-4.9 4 2.2-13 7Z"
        }
        "iris" => {
            "M15.1 2a14 14 0 0 0-11 6l7 12.2L15 13.4 12.8 9.5ZM17.6 2a14 14 0 0 1 11.2 8H14ZM30 12a14 14 0 0 1-1.3 11.4L22 12ZM27.2 25.3A14 14 0 0 1 15.6 30l7.2-12.5ZM13.1 29.8A14 14 0 0 1 3.7 22h14ZM2.8 20A14 14 0 0 1 3 10.4L8.5 20Z"
        }
        "bolt" => "M17 2H28L19 13H28L6 31L13 19H4Z",
        "stack" => "M3 4h25v6H3ZM3 13h7v15H3ZM13 13h15v6H13ZM13 22h15v6H13Z",
        "grid" => "M3 3h11v11H3zM18 3h11v11H18zM3 18h11v11H3zM18 18h11v11H18Z",
        "crystal" => {
            "M16 1L29 13L16 31L3 13ZM16 5L11 13L16 26L21 13ZM13 7L6 13H9ZM19 7L23 13H26ZM6 15L13 24L9 15ZM26 15L19 24L23 15Z"
        }
        "cog" => {
            "M12 2H20L21 6L25 5L30 12L27 16L30 20L25 27L21 26L20 30H12L11 26L7 27L2 20L5 16L2 12L7 5L11 6ZM22 16A6 6 0 1 0 10 16A6 6 0 1 0 22 16"
        }
        _ => unreachable!("unknown resource glyph"),
    }
}
