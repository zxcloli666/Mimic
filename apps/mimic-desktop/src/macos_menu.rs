#[cfg(target_os = "macos")]
pub fn install_macos_menu() {
    use objc2::runtime::Sel;
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
    use objc2_foundation::NSString;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    let cmd = NSEventModifierFlags::Command;
    let cmd_shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;

    let main_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(""));

    let app_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Mimic"));
    app_menu.addItem(&make_item(mtm, "Скрыть Mimic", sel!(hide:), "h", cmd));
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    app_menu.addItem(&make_item(mtm, "Завершить Mimic", sel!(terminate:), "q", cmd));
    add_submenu(mtm, &main_menu, "Mimic", &app_menu);

    let edit_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Правка"));
    edit_menu.addItem(&make_item(mtm, "Отменить", sel!(undo:), "z", cmd));
    edit_menu.addItem(&make_item(mtm, "Повторить", sel!(redo:), "z", cmd_shift));
    edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
    edit_menu.addItem(&make_item(mtm, "Вырезать", sel!(cut:), "x", cmd));
    edit_menu.addItem(&make_item(mtm, "Копировать", sel!(copy:), "c", cmd));
    edit_menu.addItem(&make_item(mtm, "Вставить", sel!(paste:), "v", cmd));
    edit_menu.addItem(&make_item(mtm, "Выделить всё", sel!(selectAll:), "a", cmd));
    add_submenu(mtm, &main_menu, "Правка", &edit_menu);

    let window_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Окно"));
    window_menu.addItem(&make_item(
        mtm,
        "Свернуть",
        sel!(performMiniaturize:),
        "m",
        cmd,
    ));
    window_menu.addItem(&make_item(mtm, "Закрыть", sel!(performClose:), "w", cmd));
    add_submenu(mtm, &main_menu, "Окно", &window_menu);

    let app = NSApplication::sharedApplication(mtm);
    app.setMainMenu(Some(&main_menu));
    app.setWindowsMenu(Some(&window_menu));

    fn make_item(
        mtm: MainThreadMarker,
        title: &str,
        action: Sel,
        key: &str,
        modifiers: NSEventModifierFlags,
    ) -> objc2::rc::Retained<NSMenuItem> {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        item.setKeyEquivalentModifierMask(modifiers);
        item
    }

    fn add_submenu(mtm: MainThreadMarker, parent: &NSMenu, title: &str, submenu: &NSMenu) {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &NSString::from_str(title),
                None,
                &NSString::from_str(""),
            )
        };
        item.setSubmenu(Some(submenu));
        parent.addItem(&item);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn install_macos_menu() {}
