//! Color schemes that people use, to try our colors on. From the collection
//! <https://github.com/mbadolato/iTerm2-Color-Schemes>, except the last two, which are the
//! defaults of xterm and of the terminal of Windows.

/// The name, text and background, then red, green, yellow, blue, magenta and cyan.
type Scheme = (&'static str, &'static str, &'static str, [&'static str; 6]);

#[rustfmt::skip]
pub const SCHEMES: [Scheme; 27] = [
    ("Adwaita Dark", "#ffffff", "#1c1c1f", ["#c01c28", "#2ec27e", "#f5c211", "#1e78e4", "#9841bb", "#0ab9dc"]),
    ("Adwaita", "#1d1d20", "#ffffff", ["#c01c28", "#26a269", "#a2734c", "#12488b", "#a347ba", "#2aa1b3"]),
    ("Atom One Light", "#383a42", "#fafafa", ["#de3e35", "#3f953a", "#d2b67c", "#2f5af3", "#950095", "#0184bc"]),
    ("Builtin Dark", "#bbbbbb", "#000000", ["#bb0000", "#00bb00", "#bbbb00", "#0d0dc8", "#bb00bb", "#00bbbb"]),
    ("Builtin Light", "#000000", "#ffffff", ["#bb0000", "#00bb00", "#bbbb00", "#0000bb", "#bb00bb", "#00bbbb"]),
    ("Catppuccin Latte", "#4c4f69", "#eff1f5", ["#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299"]),
    ("Catppuccin Mocha", "#cdd6f4", "#1e1e2e", ["#f38ba8", "#a6e3a1", "#f9e2af", "#89b4fa", "#f5c2e7", "#94e2d5"]),
    ("Dark+", "#cccccc", "#1e1e1e", ["#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd"]),
    ("Dracula", "#f8f8f2", "#282a36", ["#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd"]),
    ("Everforest Light Med", "#5c6a72", "#efebd4", ["#e67e80", "#9ab373", "#c1a266", "#7fbbb3", "#d699b6", "#83c092"]),
    ("GitHub Dark", "#8b949e", "#101216", ["#f78166", "#56d364", "#e3b341", "#6ca4f8", "#db61a2", "#2b7489"]),
    ("GitHub Light Default", "#1f2328", "#ffffff", ["#cf222e", "#116329", "#4d2d00", "#0969da", "#8250df", "#1b7c83"]),
    ("Gruvbox Dark", "#ebdbb2", "#282828", ["#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a"]),
    ("Gruvbox Light", "#3c3836", "#fbf1c7", ["#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a"]),
    ("Kanagawa Wave", "#dcd7ba", "#1f1f28", ["#c34043", "#76946a", "#c0a36e", "#7e9cd8", "#957fb8", "#6a9589"]),
    ("Light Owl", "#403f53", "#fbfbfb", ["#de3d3b", "#08916a", "#e0af02", "#288ed7", "#d6438a", "#2aa298"]),
    ("Nord Light", "#414858", "#e5e9f0", ["#bf616a", "#96b17f", "#c5a565", "#81a1c1", "#b48ead", "#7bb3c3"]),
    ("Nord", "#d8dee9", "#2e3440", ["#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0"]),
    ("One Half Light", "#383a42", "#fafafa", ["#e45649", "#50a14f", "#c18401", "#0184bc", "#a626a4", "#0997b3"]),
    ("Rose Pine Dawn", "#575279", "#faf4ed", ["#b4637a", "#286983", "#ea9d34", "#56949f", "#907aa9", "#d7827e"]),
    ("TokyoNight Day", "#3760bf", "#e1e2e7", ["#f52a65", "#587539", "#8c6c3e", "#2e7de9", "#9854f1", "#007197"]),
    ("TokyoNight", "#c0caf5", "#1a1b26", ["#f7768e", "#9ece6a", "#e0af68", "#7aa2f7", "#bb9af7", "#7dcfff"]),
    ("Ubuntu", "#eeeeec", "#300a24", ["#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a"]),
    ("iTerm2 Solarized Dark", "#839496", "#002b36", ["#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198"]),
    ("iTerm2 Solarized Light", "#657b83", "#fdf6e3", ["#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198"]),
    ("xterm", "#e5e5e5", "#000000", ["#cd0000", "#00cd00", "#cdcd00", "#0000ee", "#cd00cd", "#00cdcd"]),
    ("Campbell (Windows Terminal)", "#cccccc", "#0c0c0c", ["#c50f1f", "#13a10e", "#c19c00", "#0037da", "#881798", "#3a96dd"]),
];
