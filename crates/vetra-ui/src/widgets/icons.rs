use gpui::{
    App, Bounds, DevicePixels, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, Point, RenderImage, RenderOnce, SharedString, SvgRenderer,
    SvgSize, TextLayout, TransformationMatrix, Window, canvas, div, img, point, prelude::*, px,
    size,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Built-in crisp Lucide vector icons rasterized via GPUI's `SvgRenderer` (`resvg` 2x supersampled GPU atlas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconGlyph {
    ArrowLeft,
    ArrowRight,
    RotateCw,
    Plus,
    Close,
    Menu,
    MoreVertical,
    MoreHorizontal,
    VetraLogo,
    Search,
    Globe,
    Settings,
    Info,
    History,
    Trash2,
    LoaderCircle,
    Check,
    Minus,
    ChevronLeft,
    ChevronRight,
    ChevronsRight,
    ChevronDown,
    ChevronUp,
    ScrollbarCaretUp,
    ScrollbarCaretDown,
    File,
    FileText,
    SlidersHorizontal,
    PanelTop,
    Keyboard,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
    Spacer,
    FlexibleSpacer,
    Volume2,
    VolumeOff,
    HatGlasses,
    Shield,
    MapPin,
    Camera,
    Mic,
    Bell,
    Clipboard,
    Monitor,
    PopupBlocked,
    ExternalLink,
    ZoomIn,
    ZoomOut,
    AppWindow,
    LogOut,
    Download,
    FolderOpen,
    Pause,
    Play,
    Copy,
    BrushCleaning,
    SeparatorVertical,
    WindowControls,
    Undo2,
    Redo2,
    Lock,
    TriangleAlert,
    Cookie,
    RotateCcw,
    SiteTune,
    Bookmark,
    BookmarkFilled,
    Folder,
    FolderPlus,
    Pencil,
    GripVertical,
    Puzzle,
    Pin,
    PinOff,
    Package,
}

impl IconGlyph {
    pub const ALL: &[Self] = &[
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::RotateCw,
        Self::Plus,
        Self::Close,
        Self::Menu,
        Self::MoreVertical,
        Self::MoreHorizontal,
        Self::VetraLogo,
        Self::Search,
        Self::Globe,
        Self::Settings,
        Self::Info,
        Self::History,
        Self::Trash2,
        Self::LoaderCircle,
        Self::Check,
        Self::Minus,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronsRight,
        Self::ChevronDown,
        Self::ChevronUp,
        Self::ScrollbarCaretUp,
        Self::ScrollbarCaretDown,
        Self::File,
        Self::FileText,
        Self::SlidersHorizontal,
        Self::PanelTop,
        Self::Keyboard,
        Self::WindowMinimize,
        Self::WindowMaximize,
        Self::WindowRestore,
        Self::WindowClose,
        Self::Spacer,
        Self::Volume2,
        Self::VolumeOff,
        Self::HatGlasses,
        Self::Shield,
        Self::MapPin,
        Self::Camera,
        Self::Mic,
        Self::Bell,
        Self::Clipboard,
        Self::Monitor,
        Self::PopupBlocked,
        Self::ExternalLink,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::AppWindow,
        Self::LogOut,
        Self::Download,
        Self::FolderOpen,
        Self::Pause,
        Self::Play,
        Self::Copy,
        Self::BrushCleaning,
        Self::SeparatorVertical,
        Self::WindowControls,
        Self::Undo2,
        Self::Redo2,
        Self::Lock,
        Self::TriangleAlert,
        Self::Cookie,
        Self::RotateCcw,
        Self::SiteTune,
        Self::Bookmark,
        Self::BookmarkFilled,
        Self::Folder,
        Self::FolderPlus,
        Self::Pencil,
        Self::GripVertical,
        Self::Puzzle,
        Self::Pin,
        Self::PinOff,
        Self::Package,
    ];

    #[must_use]
    pub const fn cache_key(self) -> &'static str {
        match self {
            Self::ArrowLeft => "vetra://icons/arrow-left.svg",
            Self::ArrowRight => "vetra://icons/arrow-right.svg",
            Self::RotateCw => "vetra://icons/rotate-cw.svg",
            Self::Plus => "vetra://icons/plus.svg",
            Self::Close => "vetra://icons/close.svg",
            Self::Menu => "vetra://icons/menu.svg",
            Self::MoreVertical => "vetra://icons/more-vertical.svg",
            Self::MoreHorizontal => "vetra://icons/more-horizontal.svg",
            Self::VetraLogo => "vetra://icons/vetra-logo.svg",
            Self::Search => "vetra://icons/search.svg",
            Self::Globe => "vetra://icons/globe.svg",
            Self::Settings => "vetra://icons/settings.svg",
            Self::Info => "vetra://icons/info.svg",
            Self::History => "vetra://icons/history.svg",
            Self::Trash2 => "vetra://icons/trash-2.svg",
            Self::LoaderCircle => "vetra://icons/loader-circle.svg",
            Self::Check => "vetra://icons/check.svg",
            Self::Minus => "vetra://icons/minus.svg",
            Self::ChevronLeft => "vetra://icons/chevron-left.svg",
            Self::ChevronRight => "vetra://icons/chevron-right.svg",
            Self::ChevronsRight => "vetra://icons/chevrons-right.svg",
            Self::ChevronDown => "vetra://icons/chevron-down.svg",
            Self::ChevronUp => "vetra://icons/chevron-up.svg",
            Self::ScrollbarCaretUp => "vetra://icons/scrollbar-caret-up.svg",
            Self::ScrollbarCaretDown => "vetra://icons/scrollbar-caret-down.svg",
            Self::File => "vetra://icons/file.svg",
            Self::FileText => "vetra://icons/file-text.svg",
            Self::SlidersHorizontal => "vetra://icons/sliders-horizontal.svg",
            Self::PanelTop => "vetra://icons/panel-top.svg",
            Self::Keyboard => "vetra://icons/keyboard.svg",
            Self::WindowMinimize => "vetra://icons/window-minimize.svg",
            Self::WindowMaximize => "vetra://icons/window-maximize.svg",
            Self::WindowRestore => "vetra://icons/window-restore.svg",
            Self::WindowClose => "vetra://icons/window-close.svg",
            Self::Spacer => "vetra://icons/spacer.svg",
            Self::FlexibleSpacer => "vetra://icons/flexible-spacer.svg",
            Self::Volume2 => "vetra://icons/volume-2.svg",
            Self::VolumeOff => "vetra://icons/volume-off.svg",
            Self::HatGlasses => "vetra://icons/hat-glasses.svg",
            Self::Shield => "vetra://icons/shield.svg",
            Self::MapPin => "vetra://icons/map-pin.svg",
            Self::Camera => "vetra://icons/camera.svg",
            Self::Mic => "vetra://icons/mic.svg",
            Self::Bell => "vetra://icons/bell.svg",
            Self::Clipboard => "vetra://icons/clipboard.svg",
            Self::Monitor => "vetra://icons/monitor.svg",
            Self::PopupBlocked => "vetra://icons/popup-blocked.svg",
            Self::ExternalLink => "vetra://icons/external-link.svg",
            Self::ZoomIn => "vetra://icons/zoom-in.svg",
            Self::ZoomOut => "vetra://icons/zoom-out.svg",
            Self::AppWindow => "vetra://icons/app-window.svg",
            Self::LogOut => "vetra://icons/log-out.svg",
            Self::Download => "vetra://icons/download.svg",
            Self::FolderOpen => "vetra://icons/folder-open.svg",
            Self::Pause => "vetra://icons/pause.svg",
            Self::Play => "vetra://icons/play.svg",
            Self::Copy => "vetra://icons/copy.svg",
            Self::BrushCleaning => "vetra://icons/brush-cleaning.svg",
            Self::SeparatorVertical => "vetra://icons/separator-vertical.svg",
            Self::WindowControls => "vetra://icons/window-controls.svg",
            Self::Undo2 => "vetra://icons/undo-2.svg",
            Self::Redo2 => "vetra://icons/redo-2.svg",
            Self::Lock => "vetra://icons/lock.svg",
            Self::TriangleAlert => "vetra://icons/triangle-alert.svg",
            Self::Cookie => "vetra://icons/cookie.svg",
            Self::RotateCcw => "vetra://icons/rotate-ccw.svg",
            Self::SiteTune => "vetra://icons/site-tune.svg",
            Self::Bookmark => "vetra://icons/bookmark.svg",
            Self::BookmarkFilled => "vetra://icons/bookmark-filled.svg",
            Self::Folder => "vetra://icons/folder.svg",
            Self::FolderPlus => "vetra://icons/folder-plus.svg",
            Self::Pencil => "vetra://icons/pencil.svg",
            Self::GripVertical => "vetra://icons/grip-vertical.svg",
            Self::Puzzle => "vetra://icons/puzzle.svg",
            Self::Pin => "vetra://icons/pin.svg",
            Self::PinOff => "vetra://icons/pin-off.svg",
            Self::Package => "vetra://icons/package.svg",
        }
    }

    #[must_use]
    pub const fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::ArrowLeft => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>"##,
            Self::ArrowRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></svg>"##,
            Self::RotateCw => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"##,
            Self::Plus => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##,
            Self::Close => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"##,
            Self::Menu => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="18" y2="18"/></svg>"##,
            Self::MoreVertical => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><circle cx="12" cy="5" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="12" cy="19" r="1.8"/></svg>"##,
            Self::MoreHorizontal => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>"##,
            Self::VetraLogo => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256"><g transform="translate(128 128) scale(1.36) translate(-133.1 -123.8)" fill="#000000"><path d="M 192 74 C 158 86, 114 100, 82 118 L 92 135 C 122 116, 156 102, 182 90 Z" fill-opacity="0.96"/><path d="M 166 123 C 142 133, 116 144, 98 158 L 107 172 C 126 158, 143 147, 158 139 Z" fill-opacity="0.96"/><path d="M 102.1 162 C 118 174, 142 170, 161.5 155 C 153 171, 147 183, 142 192 C 134 201, 121 201, 114 185 Z"/><path d="M 82.3 124 C 106 140, 148 134, 185 109.5 C 170.5 136.5, 149 156, 126 160 C 108 162, 95 154, 92.7 144 Z"/><path d="M 51.5 64.8 C 46.7 55.5, 50.2 51.5, 58.5 51.5 C 73.5 51.5, 85.5 56.7, 90.2 67.2 C 99.2 87.1, 110 96, 128 97 C 152 98, 184 76, 216 50 C 202 86, 174 116, 138 123 C 120.6 126.1, 105.6 124.2, 93.1 119 C 82.9 114.7, 71.1 102.5, 65.2 91 Z"/></g></svg>"##,
            Self::Search => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"##,
            Self::Globe => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>"##,
            Self::Settings => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"##,
            Self::Info => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"##,
            Self::History => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/></svg>"##,
            Self::Trash2 => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>"##,
            Self::LoaderCircle => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" stroke-opacity="0.24"/><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"##,
            Self::Check => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##,
            Self::Minus => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"##,
            Self::ChevronLeft => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>"##,
            Self::ChevronRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"##,
            Self::ChevronsRight => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 17 5-5-5-5"/><path d="m13 17 5-5-5-5"/></svg>"##,
            Self::ChevronDown => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##,
            Self::ChevronUp => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"##,
            Self::ScrollbarCaretUp => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><path d="M9.77 4.19A2.75 2.75 0 0 1 14.23 4.19L23.48 16.97A2.75 2.75 0 0 1 21.25 21.33L2.75 21.33A2.75 2.75 0 0 1 0.52 16.97Z"/></svg>"##,
            Self::ScrollbarCaretDown => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000"><path d="M14.23 19.81A2.75 2.75 0 0 1 9.77 19.81L0.52 7.03A2.75 2.75 0 0 1 2.75 2.67L21.25 2.67A2.75 2.75 0 0 1 23.48 7.03Z"/></svg>"##,
            Self::File => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"##,
            Self::FileText => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"##,
            Self::SlidersHorizontal => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"##,
            Self::PanelTop => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/></svg>"##,
            Self::Keyboard => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01"/><path d="M10 8h.01"/><path d="M14 8h.01"/><path d="M18 8h.01"/><path d="M8 12h.01"/><path d="M12 12h.01"/><path d="M16 12h.01"/><path d="M7 16h10"/></svg>"##,
            Self::WindowMinimize => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.25" stroke-linecap="square"><path d="M3.5 8.5h9"/></svg>"##,
            Self::WindowMaximize => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.2" stroke-linejoin="miter"><rect x="3.5" y="3.5" width="9" height="9"/></svg>"##,
            Self::WindowRestore => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.2" stroke-linejoin="miter"><rect x="3.5" y="5.5" width="7" height="7"/><path d="M5.5 5.5v-2h7v7h-2"/></svg>"##,
            Self::WindowClose => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.25" stroke-linecap="square"><path d="M3.75 3.75l8.5 8.5"/><path d="M12.25 3.75l-8.5 8.5"/></svg>"##,
            Self::Spacer => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M22 17v1c0 .5-.5 1-1 1H3c-.5 0-1-.5-1-1v-1"/><path d="M8 12h8" stroke-dasharray="2 3"/></svg>"##,
            Self::FlexibleSpacer => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M3 5v14"/><path d="M21 5v14"/><path d="M7 12h10"/><path d="m10 9-3 3 3 3"/><path d="m14 9 3 3-3 3"/></svg>"##,
            Self::SeparatorVertical => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" x2="12" y1="3" y2="21"/></svg>"##,
            Self::WindowControls => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><line x1="2" x2="6.5" y1="12" y2="12"/><rect x="9.5" y="9" width="5" height="6" rx="0.5"/><path d="m17.5 9.5 4.5 5"/><path d="m22 9.5-4.5 5"/></svg>"##,
            Self::Undo2 => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"/></svg>"##,
            Self::Redo2 => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 14 5-5-5-5"/><path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13"/></svg>"##,
            Self::Volume2 => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/></svg>"##,
            Self::VolumeOff => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 9a5 5 0 0 1 .95 2.293"/><path d="M19.364 5.636a9 9 0 0 1 1.889 9.96"/><path d="m2 2 20 20"/><path d="m7 7-.587.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298V11"/><path d="M9.828 4.172A.686.686 0 0 1 11 4.657v.686"/></svg>"##,
            Self::HatGlasses => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 18a2 2 0 0 0-4 0"/><path d="m19 11-2.11-6.657a2 2 0 0 0-2.752-1.148l-1.276.61A2 2 0 0 1 12 4H8.5a2 2 0 0 0-1.925 1.456L5 11"/><path d="M2 11h20"/><circle cx="17" cy="18" r="3"/><circle cx="7" cy="18" r="3"/></svg>"##,
            Self::Shield => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>"##,
            Self::MapPin => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/><circle cx="12" cy="10" r="3"/></svg>"##,
            Self::Camera => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z"/><circle cx="12" cy="13" r="3"/></svg>"##,
            Self::Mic => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>"##,
            Self::Bell => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>"##,
            Self::Clipboard => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/></svg>"##,
            Self::Monitor => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"##,
            Self::PopupBlocked => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M13 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5"/><path d="M3 9h10"/><path d="m21 3-5 5"/><path d="m16 3 5 5"/></svg>"##,
            Self::ExternalLink => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/></svg>"##,
            Self::ZoomIn => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" x2="16.65" y1="21" y2="16.65"/><line x1="11" x2="11" y1="8" y2="14"/><line x1="8" x2="14" y1="11" y2="11"/></svg>"##,
            Self::ZoomOut => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" x2="16.65" y1="21" y2="16.65"/><line x1="8" x2="14" y1="11" y2="11"/></svg>"##,
            Self::AppWindow => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="20" height="16" rx="2"/><path d="M10 4v4"/><path d="M2 8h20"/><path d="M6 4v4"/></svg>"##,
            Self::LogOut => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/></svg>"##,
            Self::Download => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>"##,
            Self::FolderOpen => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/></svg>"##,
            Self::Pause => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/></svg>"##,
            Self::Play => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 3 20 12 6 21 6 3"/></svg>"##,
            Self::Copy => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"##,
            Self::BrushCleaning => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m16 22-1-4"/><path d="M19 14a1 1 0 0 0 1-1v-1a2 2 0 0 0-2-2h-3a1 1 0 0 1-1-1V4a2 2 0 0 0-4 0v5a1 1 0 0 1-1 1H6a2 2 0 0 0-2 2v1a1 1 0 0 0 1 1"/><path d="M19 14H5l-1.973 6.767A1 1 0 0 0 4 22h16a1 1 0 0 0 .973-1.233z"/><path d="m8 22 1-4"/></svg>"##,
            Self::Lock => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"##,
            Self::TriangleAlert => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>"##,
            Self::Cookie => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a10 10 0 1 0 10 10 4 4 0 0 1-5-5 4 4 0 0 1-5-5"/><path d="M8.5 8.5v.01"/><path d="M16 15.5v.01"/><path d="M12 12v.01"/><path d="M11 17v.01"/><path d="M7 14v.01"/></svg>"##,
            Self::RotateCcw => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>"##,
            Self::SiteTune => br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.45" stroke-linecap="round"><line x1="2" x2="8" y1="5" y2="5"/><line x1="11" x2="14" y1="5" y2="5"/><line x1="10.5" x2="10.5" y1="2.5" y2="7.5"/><line x1="2" x2="5" y1="11" y2="11"/><line x1="8" x2="14" y1="11" y2="11"/><line x1="5.5" x2="5.5" y1="8.5" y2="13.5"/></svg>"##,
            Self::Bookmark => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/></svg>"##,
            Self::BookmarkFilled => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000" stroke="#000000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/></svg>"##,
            Self::Folder => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"##,
            Self::FolderPlus => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"##,
            Self::Pencil => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></svg>"##,
            Self::GripVertical => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/></svg>"##,
            Self::Puzzle => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/></svg>"##,
            Self::Pin => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/></svg>"##,
            Self::PinOff => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"/><path d="m2 2 20 20"/><path d="M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11"/></svg>"##,
            Self::Package => br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><polyline points="3.29 7 12 12 20.71 7"/><path d="m7.5 4.27 9 5.15"/></svg>"##,
        }
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct VectorIcon {
    glyph: IconGlyph,
    size_px: f32,
    color: Option<Hsla>,
    rotation_rad: f32,
    scale: f32,
    opacity: f32,
}

impl VectorIcon {
    pub fn new(glyph: IconGlyph) -> Self {
        Self {
            glyph,
            size_px: 16.0,
            color: None,
            rotation_rad: 0.0,
            scale: 1.0,
            opacity: 1.0,
        }
    }

    pub fn size(mut self, size_px: f32) -> Self {
        self.size_px = size_px;
        self
    }

    pub fn stroke_width(self, _stroke_width: f32) -> Self {
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    pub fn rotate(mut self, angle_rad: f32) -> Self {
        self.rotation_rad = angle_rad;
        self
    }

    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl RenderOnce for VectorIcon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let glyph = self.glyph;
        let explicit_color = self.color;
        let rotation_rad = self.rotation_rad;
        let scale = self.scale;
        let opacity = self.opacity.clamp(0.0, 1.0);

        div()
            .w(px(self.size_px))
            .h(px(self.size_px))
            .flex_shrink_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        if opacity <= f32::EPSILON || scale <= f32::EPSILON {
                            return;
                        }
                        let mut color = explicit_color.unwrap_or_else(|| window.text_style().color);
                        color.a *= opacity;
                        let transformation = icon_transform_matrix(
                            bounds.center(),
                            window.scale_factor(),
                            rotation_rad,
                            scale,
                        );
                        let _ = window.paint_svg(
                            bounds,
                            SharedString::from(glyph.cache_key()),
                            Some(glyph.svg_bytes()),
                            transformation,
                            color,
                            cx,
                        );
                    },
                )
                .size_full(),
            )
    }
}

pub const ABOUT_APP_ICON_SIZE_PX: f32 = 64.0;
const APP_ICON_SVG: &[u8] = include_bytes!("../../../../assets/icon.svg");
const MAX_CACHED_APP_ICON_SCALES: usize = 8;

/// Crisp DPI-aware full-color brand icon rasterized at exact device-pixel dimensions from `assets/icon.svg`.
#[derive(IntoElement)]
pub struct AppIcon {
    size_px: f32,
}

impl AppIcon {
    #[must_use]
    pub const fn new(size_px: f32) -> Self {
        Self { size_px }
    }

    #[must_use]
    pub const fn size_px(&self) -> f32 {
        self.size_px
    }

    pub fn rasterize(
        &self,
        scale_factor: f32,
        svg_renderer: &SvgRenderer,
    ) -> Option<Arc<RenderImage>> {
        static CACHE: OnceLock<Mutex<HashMap<i32, Arc<RenderImage>>>> = OnceLock::new();

        if !self.size_px.is_finite() || self.size_px <= 0.0 {
            return None;
        }
        let safe_scale = if scale_factor.is_finite() {
            scale_factor.max(0.25)
        } else {
            1.0
        };
        let device_px =
            vetra_core::num::f32_to_i32((self.size_px * safe_scale).round().clamp(1.0, 2048.0));
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

        if let Ok(guard) = cache.lock()
            && let Some(existing) = guard.get(&device_px)
        {
            return Some(Arc::clone(existing));
        }

        let parsed = svg_renderer.parse_svg(APP_ICON_SVG).ok()?;
        let target_size =
            SvgSize::ExactSize(size(DevicePixels(device_px), DevicePixels(device_px)));
        let rendered = svg_renderer.render_parsed(&parsed, target_size).ok()?;

        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= MAX_CACHED_APP_ICON_SCALES && !guard.contains_key(&device_px) {
                guard.clear();
            }
            let entry = guard
                .entry(device_px)
                .or_insert_with(|| Arc::clone(&rendered));
            return Some(Arc::clone(entry));
        }

        Some(rendered)
    }
}

impl RenderOnce for AppIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let render_img = self.rasterize(window.scale_factor(), &cx.svg_renderer());
        let size_px = self.size_px;
        div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .when_some(render_img, |slot, image| {
                slot.child(img(image).w(px(size_px)).h(px(size_px)).flex_shrink_0())
            })
    }
}

/// Builds a physical-pixel 2D rotation + uniform scale matrix around `center` for `Window::paint_svg`.
#[must_use]
pub fn icon_transform_matrix(
    center: Point<Pixels>,
    scale_factor: f32,
    angle_rad: f32,
    scale: f32,
) -> TransformationMatrix {
    if angle_rad.abs() <= f32::EPSILON && (scale - 1.0).abs() <= f32::EPSILON {
        return TransformationMatrix::unit();
    }
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let rs = scale * cos_a;
    let ss = scale * sin_a;
    let center_phys = (
        f32::from(center.x) * scale_factor,
        f32::from(center.y) * scale_factor,
    );
    TransformationMatrix {
        rotation_scale: [[rs, -ss], [ss, rs]],
        translation: [
            center_phys.0 * (1.0 - rs) + center_phys.1 * ss,
            center_phys.1 * (1.0 - rs) - center_phys.0 * ss,
        ],
    }
}

/// Builds a physical-pixel 2D rotation matrix around `center` for `Window::paint_svg`.
#[must_use]
pub fn icon_rotation_matrix(
    center: Point<Pixels>,
    scale_factor: f32,
    angle_rad: f32,
) -> TransformationMatrix {
    icon_transform_matrix(center, scale_factor, angle_rad, 1.0)
}

/// Computes the vertical offset (`delta_y`) needed so GPUI's `ShapedLine::paint` aligns a
/// single-line UI control label's optical glyph height (weighted `2:1` between `cap_height`
/// and `x_height`) with the geometric vertical center of its line box.
#[must_use]
pub fn optical_baseline_delta(
    ascent: Pixels,
    descent: Pixels,
    cap_height: Pixels,
    x_height: Pixels,
) -> Pixels {
    if cap_height <= px(0.0) {
        return px(0.0);
    }
    let optical_height = if x_height > px(0.0) && x_height <= cap_height {
        (cap_height * 2.0 + x_height) / 3.0
    } else {
        cap_height
    };
    (optical_height - (ascent - descent)) * 0.5
}

/// Resolves `cap_height` and `x_height` for a shaped line's primary font (or the active
/// `window.text_style()` fallback) and returns [`optical_baseline_delta`].
#[must_use]
pub fn resolve_optical_baseline_delta(
    ascent: Pixels,
    descent: Pixels,
    font_size: Pixels,
    first_run_font_id: Option<gpui::FontId>,
    window: &Window,
) -> Pixels {
    let font_id = first_run_font_id.unwrap_or_else(|| {
        window
            .text_system()
            .resolve_font(&window.text_style().font())
    });
    let cap_height = window.text_system().cap_height(font_id, font_size);
    let x_height = window.text_system().x_height(font_id, font_size);
    optical_baseline_delta(ascent, descent, cap_height, x_height)
}

/// Single-line label element for tabs, buttons, dropdown triggers, and menu items.
///
/// Preserves GPUI's exact `TextLayout` measurement, truncation, and `:hover` color inheritance
/// while shifting the painted baseline from DirectWrite's `ascent - descent` box center to the
/// font's optical `cap_height` / `x_height` center.
pub struct UiLabel {
    text: SharedString,
}

impl UiLabel {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }

    #[must_use]
    pub fn shift_bounds(bounds: Bounds<Pixels>, delta_y: Pixels) -> Bounds<Pixels> {
        Bounds::new(
            point(bounds.origin.x, bounds.origin.y + delta_y),
            bounds.size,
        )
    }
}

impl Element for UiLabel {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        <SharedString as Element>::request_layout(&mut self.text, id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let delta_y = text_layout
            .line_layout_for_index(0)
            .map_or(px(0.0), |line| {
                resolve_optical_baseline_delta(
                    line.ascent(),
                    line.descent(),
                    line.font_size(),
                    line.runs().first().map(|run| run.font_id),
                    window,
                )
            });
        let shifted = Self::shift_bounds(bounds, delta_y);
        <SharedString as Element>::prepaint(
            &mut self.text,
            id,
            inspector_id,
            shifted,
            text_layout,
            window,
            cx,
        );
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        <SharedString as Element>::paint(
            &mut self.text,
            id,
            inspector_id,
            bounds,
            text_layout,
            prepaint,
            window,
            cx,
        );
    }
}
