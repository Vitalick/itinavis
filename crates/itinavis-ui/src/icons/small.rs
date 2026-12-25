//! Optical sizes for the controls used by Itinavis. Stroke centers lie on
//! half pixels on a 12 px grid. Keep counters open by omitting fine detail.
//! The regular artwork is still used at 150% and above.

pub(super) fn path(name: &str) -> Option<&'static str> {
    Some(match name {
        // Navigation and transfers
        "arrow-down" => "M5.5 1v9M2 7l3.5 3.5L9 7",
        "arrow-up" => "M5.5 11V2M2 5l3.5-3.5L9 5",
        "arrow-left" => "M11 5.5H2M5 2L1.5 5.5 5 9",
        "arrow-right" => "M1 5.5h9M7 2l3.5 3.5L7 9",
        "arrow-up-down" => "M3.5 10V1.5L1 4M8.5 2v8.5L11 8",
        "arrow-left-right" => "M10 3.5H1.5L4 1M2 8.5h8.5L8 11",
        "arrow-right-left" => "M2 3.5h8.5L8 1M10 8.5H1.5L4 11",
        "arrow-down-to-line" => "M5.5 1v7M3 5.5l2.5 2.5L8 5.5M1.5 10.5h8",
        "arrow-down-a-z" => "M2.5 1v9L.5 8M2.5 10l2-2M6.5 5l2-4 2 4M7.5 3.5h2M6.5 6.5h4l-4 4h4",
        "chevron-down" => "M2 4l4 4 4-4",
        "chevron-up" => "M2 8l4-4 4 4",
        "chevron-left" => "M8 2L4 6l4 4",
        "chevron-right" => "M4 2l4 4-4 4",
        "corner-down-left" => "M10.5 2v5.5h-9L5 4M1.5 7.5L5 11",
        "external-link" => "M7 1.5h3.5V5M10 2L5 7M4.5 2.5h-3v8h8v-3",
        "undo" | "undo-2" => "M1.5 2v4.5H6M1.5 6.5C4 1 11 2 10.5 9.5",
        "redo-2" => "M10.5 2v4.5H6M10.5 6.5C8 1 1 2 1.5 9.5",
        "refresh-cw" => "M1 5a5 5 0 0 1 9.5-.5H7.5M10.5 4.5v-3M11 7a5 5 0 0 1-9.5.5h3M1.5 7.5v3",
        "rotate-ccw" => "M1.5 1v3.5H5M1.5 4.5A4.6 4.6 0 1 1 2 8",
        "move" => "M1 6h10M6 1v10M3 4L1 6l2 2M9 4l2 2-2 2M4 3l2-2 2 2M4 9l2 2 2-2",
        "download" => "M5.5 1v6.5L3 5M5.5 7.5L8 5M1.5 8.5v2h9v-2",
        "eject" => "M6 1.5l5 6H1zM1 10.5h10",
        "copy" => "M4.5 4.5h6v6h-6zM7 1.5H1.5V7",
        "copy-plus" => "M3.5 3.5h8v8h-8zM7.5 5.5v4M5.5 7.5h4M7 1H1v6",
        "clipboard-paste" => "M3 2.5H1.5v8H5M4.5 1.5h4v2h-4zM6.5 5.5h5v6h-5z",
        "send" => "M1 5L11 1 7 11 5.5 6.5zM5.5 6.5L11 1",
        "link" => {
            "M4.5 4.5l2-2a2.1 2.1 0 1 1 3 3l-2 2M4.5 4.5l-2 2a2.1 2.1 0 1 0 3 3l2-2M4.5 7.5l3-3"
        }
        "combine" => "M.5.5h5v5h-5zM6.5 6.5h5v5h-5zM8 1.5h2.5V4M1.5 8v2.5H4",

        // Pane arrangements and window controls
        "app-window" => "M.5 1.5h11v9H.5zM1 4.5h10",
        "columns-2" => "M1.5 1.5h9v9h-9zM5.5 2v8",
        "columns-3" => "M.5 1.5h11v9H.5zM4.5 2v8M7.5 2v8",
        "panel-left" => "M.5 1.5h11v9H.5zM3.5 2v8",
        "panel-right" => "M.5 1.5h11v9H.5zM8.5 2v8",
        "panel-top" => "M.5 1.5h11v9H.5zM1 4.5h10",
        "panel-bottom" => "M.5 1.5h11v9H.5zM1 7.5h10",
        "panel-left-close" => "M.5 1.5h11v9H.5zM3.5 2v8M8.5 4l-2 2 2 2",
        "panel-right-close" => "M.5 1.5h11v9H.5zM8.5 2v8M3.5 4l2 2-2 2",
        "panel-right-open" => "M.5 1.5h11v9H.5zM8.5 2v8M5.5 4l-2 2 2 2",
        "panels-top-left" => "M.5 1.5h11v9H.5zM1 4.5h10M4.5 5v5",
        "table-properties" => "M.5 1.5h11v9H.5zM1 4.5h10M4.5 2v8M5 7.5h6",
        "gallery-horizontal" => "M3.5 1.5h5v9h-5zM.5 2v8M11.5 2v8",
        "grid-2x2" => "M1.5 1.5h9v9h-9zM5.5 2v8M2 5.5h8",
        "grid-3x3" => "M.5.5h11v11H.5zM4.5 1v10M7.5 1v10M1 4.5h10M1 7.5h10",
        "layout-grid" => "M1.5 1.5h3v3h-3zM7.5 1.5h3v3h-3zM1.5 7.5h3v3h-3zM7.5 7.5h3v3h-3z",
        "layout-dashboard" => "M1.5 1.5h3v5h-3zM7.5 1.5h3v3h-3zM1.5 9.5h3M7.5 7.5h3v3h-3z",
        "layout-list" | "list-todo" => "M.5 1.5h3v3h-3zM.5 7.5h3v3h-3zM6 3.5h5M6 9.5h5",
        "grip-horizontal" => "M2 4.5h1m2.5 0h1m2.5 0h1M2 7.5h1m2.5 0h1m2.5 0h1",
        "grip-vertical" => "M4.5 2v1m0 2.5v1m0 2.5v1M7.5 2v1m0 2.5v1m0 2.5v1",
        "maximize-2" => "M7 1.5h3.5V5M10 2L7 5M1.5 7v3.5H5M2 10l3-3",
        "close" | "x" => "M2.5 2.5l7 7M2.5 9.5l7-7",
        "plus" => "M1.5 5.5h9M5.5 1.5v9",
        "minus" => "M1.5 5.5h9",
        "ellipsis" => "M1.5 5.5h1M5.5 5.5h1M9.5 5.5h1",
        "check" => "M1.5 6.5l3 3 6-6",
        "check-check" => "M.6 6.4l2.5 2.5 6-6M5.5 7.5 7 9l4.5-4.5",
        "square-check" => "M1.5 1.5h9v9h-9zM3.5 6l1.5 1.5 3.5-4",
        "square-plus" => "M.5.5h10v10H.5zM3 5.5h5M5.5 3v5",
        "square-x" => "M1.5 1.5h9v9h-9zM4 4l4 4M4 8l4-4",
        "square-arrow-out-up-right" => "M5 1.5H1.5v9h9V7M7 1.5h3.5V5M10 2L5 7",
        "pause" => "M3.5 2v8M8.5 2v8",
        "play" => "M3 1.5L10.5 6 3 10.5z",

        // Files, folders and storage
        "file" => "M2.5.5h4l3 3v8h-7zM6.5 1v3h3",
        "file-clock" => "M4 10.5H1.5V.5h5l3 3V4M11.5 8.5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8.5 7v1.5H10",
        "file-badge" => {
            "M3 10.5H1.5V.5h5l3 3M9 6.5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M5.5 8v3l1.5-1 1.5 1V8"
        }
        "file-code" => "M2.5 4V.5h4l3 3V4M2.5 10v1.5h7V10M4 5L2 7l2 2M8 5l2 2-2 2",
        "file-diff" => "M1.5.5h6l3 3v8h-9zM3.5 4.5h4M5.5 2.5v4M3.5 8.5h4",
        "file-input" => "M4.5 3V.5h4l2 2v9h-6V9M.5 6.5h7l-2-2M7.5 6.5l-2 2",
        "file-plus" => "M1.5.5h6l3 3v8h-9zM3.5 6.5h4M5.5 4.5v4",
        "folder" => "M.5 1.5h4l2 2h5v7H.5z",
        "folders" => "M3.5 1.5h3l2 2h3v5h-8zM.5 4v7.5H9",
        "folder-input" => "M.5 4V1.5h4l2 2h5v7h-11V9M1 6.5h6.5l-2-2M7.5 6.5l-2 2",
        "folder-plus" => "M.5 1.5h4l2 2h5v7H.5zM3.5 6.5h4M5.5 4.5v4",
        "folder-root" => "M.5 1.5h4l2 2h5v7H.5zM3 9V7l2.5-2 2.5 2v2",
        "folder-search" => {
            "M3 10.5H.5v-9h4l2 2h5V6M9.5 7.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M9 9l2 2"
        }
        "folder-clock" => "M3 10.5H.5v-9h4l2 2h5M11.5 8.5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8.5 7v1.5H10",
        "folder-lock" => "M3 10.5H.5v-9h4l2 2h5M5.5 7.5h6v4h-6zM7 7V6a1.5 1.5 0 0 1 3 0v1",
        "folder-sync" => "M2 10.5H.5V1.5h4l2 2h5M4 7q3-4 7 0H9M11 9q-3 4-7 0h2",
        "folder-tree" => "M.5.5h4v3h-4zM2.5 4v5.5h3M6.5 7.5h5v4h-5z",
        "hard-drive" => "M.5 6.5l2-5h7l2 5v4H.5zM1 6.5h10M3 8.5h.5m2 0H6",
        "server" => "M.5.5h11v4H.5zM.5 7.5h11v4H.5zM2.5 2.5h1M2.5 9.5h1",
        "database" => {
            "M1.5 3a4.5 2 0 1 0 9 0 4.5 2 0 1 0-9 0v6c0 2.5 9 2.5 9 0V3M1.5 6c0 2.5 9 2.5 9 0"
        }
        "disc" => "M11 6a5 5 0 1 1-10 0 5 5 0 1 1 10 0M7.5 6a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0",
        "cloud" => "M3 9.5a2.5 2.5 0 0 1-.2-5A3.5 3.5 0 0 1 9.5 5a2.25 2.25 0 0 1 0 4.5z",
        "monitor" => "M.5 1.5h11v7H.5zM5.5 9v1.5M3 10.5h6",
        "monitor-dot" => {
            "M5 1.5H.5v7h11V6M5.5 9v1.5M3 10.5h6M10.5 2.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0"
        }
        "network" => "M4.5.5h3v3h-3zM.5 8.5h3v3h-3zM8.5 8.5h3v3h-3zM5.5 4v2.5M1.5 8V6.5h9V8",
        "usb" => "M5.5 11V1L4 3M5.5 1L7 3M5.5 9l-3-3V4M5.5 8l4-3V3M9 3h1",
        "cable" => {
            "M.5 3.5h4v3h-4zM1.5 1.5v2M3.5 1.5v2M7.5 5.5h4v3h-4zM8.5 9v2M10.5 9v2M2.5 7v2a1.5 1.5 0 0 0 3 0V3a2 2 0 0 1 4 0v2"
        }
        "plug" => "M1.5 4.5h8M2.5 4.5v1a3 3 0 0 0 6 0v-1M3.5 1v3M7.5 1v3M5.5 9v2",
        "mouse" => "M2.5 4a3.5 3.5 0 0 1 7 0v4a3.5 3.5 0 0 1-7 0zM5.5 3v2",
        "mouse-pointer" => "M1 1l3 9 2-4 4-2zM6 6l5 5",

        // Search, editor and selection
        "search" => "M9 5a4 4 0 1 1-8 0 4 4 0 1 1 8 0M8 8l3 3",
        "zoom-in" => "M9.5 5a4.5 4.5 0 1 1-9 0 4.5 4.5 0 1 1 9 0M8.5 8.5L11 11M5.5 3v4M3.5 5.5h4",
        "zoom-out" => "M9.5 5a4.5 4.5 0 1 1-9 0 4.5 4.5 0 1 1 9 0M8.5 8.5L11 11M3 5.5h4",
        "text-search" => {
            "M1 1.5h10M1 4.5h3M1 7.5h2M9.5 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M9 9l2 2"
        }
        "text-wrap" => "M1 1.5h10M1 5.5h8a2 2 0 0 1 0 4H5l1.5-1.5M5 9.5l1.5 1.5M1 9.5h1.5",
        "text-cursor" => "M3.5 1.5h4M5.5 2v8M3.5 10.5h4",
        "text-cursor-input" => "M3 3.5H.5v5H3M8 3.5h3.5v5H8M3.5 1.5h4M5.5 2v8M3.5 10.5h4",
        "type" => "M1.5 4V1.5h8V4M5.5 2v8M3.5 10.5h4",
        "italic" => "M5 1.5h5M2 10.5h5M7.5 2l-3 8",
        "underline" => "M2.5 1v4a3.5 3.5 0 0 0 7 0V1M1.5 10.5h9",
        "strikethrough" => "M9 2c-4-3-9 1-4 3M7 7c5 2 0 6-5 3M1 5.5h10",
        "brackets" => "M4 1.5H2.5v9H4M8 1.5h1.5v9H8",
        "regex" => "M7.5 1v7M4.5 3l6 3M4.5 6l6-3M1.5 8.5h2v2h-2z",
        "replace" => "M.5.5h4v4h-4zM7.5 7.5h4v4h-4zM7 1.5h3v3M1.5 7v3h3",
        "pencil" => "M1 11l1-3 7-7 2 2-7 7zM7 3l2 2",
        "pencil-line" | "pen-line" => "M1 11l1-3 7-7 2 2-7 7zM7 3l2 2M7 10.5h4",
        "save" => "M1.5 1.5h7l2 2v7h-9zM4 2v2.5h3V2M3.5 10V7.5h5V10",
        "save-all" => "M3.5.5h6l2 2v6h-8zM6 1v2h2V1M5.5 8V5.5h4V8M.5 3v8.5H9",
        "eraser" => "M1 7l6-6 4 4-5.5 5.5h-1zM4 4l4 4M5 10.5h6",
        "trash" => "M1 2.5h10M4.5.5h3M2.5 3v7.5h7V3M4.5 5v3M7.5 5v3",
        "list" => "M1 2.5h1m2 0h7M1 5.5h1m2 0h7M1 8.5h1m2 0h7",
        "list-minus" => "M1 2.5h6M1 5.5h4M1 8.5h6M7 5.5h4",
        "list-check" => "M1 2.5h9M1 5.5h4M1 8.5h3M6 8l1.5 1.5L11 5",
        "list-checks" => "M.5 3l1.5 1.5 3-3M7 3.5h4M.5 9l1.5 1.5 3-3M7 9.5h4",
        "list-ordered" => "M1 2l1.5-1v3M1 7q2-1 2 0l-2 3h2M5 2.5h6M5 8.5h6",
        "list-filter-plus" => "M1 2.5h10M1 5.5h5M1 8.5h3M8.5 6v5M6 8.5h5",
        "funnel" => "M.5 1.5h11l-4.5 5v3l-2 1v-4z",
        "funnel-x" => "M4.5 10V6L1 1.5h10L8 5M8 7l3 3M8 10l3-3",
        "eye" => "M.5 6Q6-2 11.5 6Q6 14 .5 6zM7.5 6a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0",
        "eye-off" => "M1 1l10 10M1 6q.5-1 1.5-2M1 6q2 4 6 4M5 2q4 0 6 4l-1.5 2",
        "scan-eye" => {
            "M.5 3V.5H3M9 .5h2.5V3M.5 9v2.5H3M9 11.5h2.5V9M1 6q5-6 10 0-5 6-10 0zM5.5 6h1"
        }
        "flip-horizontal-2" => "M4 2L1 6l3 4zM8 2l3 4-3 4zM6 1v1m0 3v2m0 3v1",

        // Status, tools and settings
        "bookmark" => "M2.5 1.5h7v9L6 8l-3.5 2.5z",
        "book-open" => "M5.5 3Q3 1 0.5 2v8q2.5-1 5 .5Q9 9 11.5 10V2q-3-1-6 1v7",
        "pin" => "M3 1.5h6M4 2v3L2 7.5h8L8 5V2M5.5 8v3",
        "pin-off" => "M1 1l10 10M5 1.5h4M8 2v3M3 5L1.5 7.5H7M5.5 8v3",
        "clock" => "M11 6a5 5 0 1 1-10 0 5 5 0 1 1 10 0M5.5 3v3.5L8 8",
        "info" => "M11 6a5 5 0 1 1-10 0 5 5 0 1 1 10 0M5.5 5.5v3M5.5 3.5h.5",
        "signal-zero" => "M1.5 10.5h1",
        "wifi-zero" => "M5.5 9.5h1",
        "triangle-alert" => "M6 1l5.5 9.5H.5zM6 4.5v2M6 8.5h.1",
        "lock" => "M1.5 5.5h9v5h-9zM3.5 5V3a2.5 2.5 0 0 1 5 0v2M5.5 7.5v1",
        "lock-open" => "M1.5 5.5h9v5h-9zM3.5 5V3a2.5 2.5 0 0 1 5 0M5.5 7.5v1",
        "key-round" => "M5.5 6.5a3.3 3.3 0 1 1 1 1L3 11H1v-2zM8 4h.3",
        "shield" => "M1.5 2.5L6 1l4.5 1.5V6Q10 9 6 11 2 9 1.5 6z",
        "users" => {
            "M6.5 3.5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M.5 10.5q0-3 4-3t4 3M9 2a2 2 0 0 1 0 3M10 8l1.5 2"
        }
        "chart-bar" => "M1.5 1v9.5H11M4 2.5h4M4 5.5h7M4 8.5h2",
        "chart-pie" => "M4.5 1.5a4.8 4.8 0 1 0 6 6h-6zM7 1v4h4a5 5 0 0 0-4-4z",
        "ruler" => "M.5 8L8 .5 11.5 4 4 11.5zM3 6l1 1M5 4l1 1M7 2l1 1",
        "moon" => "M5 1a5.05 5.05 0 1 0 6 6 4.65 4.65 0 0 1-6-6z",
        "sun" => {
            "M8.5 6a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M6 .5V2M6 10v1.5M.5 6H2M10 6h1.5M2 2l1 1M9 9l1 1M2 10l1-1M9 3l1-1"
        }
        "sun-moon" => "M5 1a5.05 5.05 0 1 0 6 6 4.65 4.65 0 0 1-6-6zM9 1v3M7.5 2.5h3",
        "power" => "M5.5 1v5M3 3a4.5 4.5 0 1 0 6 0",
        "zap" => "M7 .5L1 7h4l-1 4.5L11 5H7z",
        "globe" => "M11 6a5 5 0 1 1-10 0 5 5 0 1 1 10 0M1 6h10M6 1C3 3 3 9 6 11 9 9 9 3 6 1z",
        "languages" => "M.5 2.5h7M3.5.5v2M6 3Q5 7 1 9M2 5l3 3M6 11l2.5-6 2.5 6M7 9.5h3",
        "layers" => "M.5 4L6 1l5.5 3L6 7zM1 8l5 3 5-3",
        "sliders-horizontal" => "M1 3.5h2M6 3.5h5M3.5 2v3M1 8.5h5M8.5 7v3M9 8.5h2",
        "palette" => "M11 6a5 5 0 1 0-5 5C9 11 5 8 8 8Q11 8 11 6zM3.5 5h.3M5.5 3.5h.3M8 5h.3",
        "settings" => {
            "M4.5 2l.5-1.5h2L7.5 2l2 .5 1 2-1 1.5 1 1.5-1 2-2 .5L7 11.5H5L4.5 10l-2-.5-1-2 1-1.5-1-1.5 1-2zM8 6a2 2 0 1 1-4 0 2 2 0 1 1 4 0"
        }
        "puzzle" => {
            "M1.5 2.5H5a1.5 1.5 0 0 1 3 0h2v3a1.5 1.5 0 0 1 0 3v2H7a1.5 1.5 0 0 0-3 0H1.5V8a1.5 1.5 0 0 0 0-3z"
        }
        "stethoscope" => {
            "M2 1.5H.5V4a3 3 0 0 0 6 0V1.5H5M3.5 7v1a3 3 0 0 0 6 0V7M11 5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0"
        }
        _ => return None,
    })
}
