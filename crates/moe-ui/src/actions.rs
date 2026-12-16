//! The window's key actions (card #691): the ones the frame binds to the shell's methods. The keymap (in the shell) names them; the frame
//! handles them, so a remote client with the same keymap behaves the same. Quit, Hide and the session menu's actions are the native window's
//! and stay in the shell.

gpui::actions!(
    moe,
    [
        NewSession, NewProject, Stop, ToggleSidebar, ToggleInspector, ToggleLang, OpenFolder, AttachImage, CopyLast, OpenSettings, FocusComposer, GoBack,
        GoForward, Minimize, Zoom, OpenBoard, ShowTerminal, ShowBrowser, ShowSide, ShowChanges, ShowDesign, ShowResources, ToggleSideArea, ClearSelection,
        FindInChat, FindNext, FindPrev, CloseFind
    ]
);
