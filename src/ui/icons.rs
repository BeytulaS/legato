//! Icons, drawn on a 24-unit grid in the Lucide style (ISC licence): 2-unit round strokes.

use rune::Icon;

macro_rules! stroke {
    ($($d:literal),+) => {
        concat!($(
            "<path d=\"", $d, "\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" fill=\"none\"/>"
        ),+)
    };
}

macro_rules! solid {
    ($($d:literal),+) => {
        concat!($(
            "<path d=\"", $d, "\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" fill=\"currentColor\"/>"
        ),+)
    };
}

macro_rules! icons {
    ($($name:ident = $slug:literal: $body:expr;)+) => {
        $(pub static $name: Icon = Icon { name: $slug, view: 24.0, body: $body };)+
    };
}

icons! {
    ZEN = "legato-zen": stroke!("M8 3H5a2 2 0 0 0-2 2v3", "M21 8V5a2 2 0 0 0-2-2h-3", "M3 16v3a2 2 0 0 0 2 2h3", "M16 21h3a2 2 0 0 0 2-2v-3");
    CLOCK = "legato-clock": stroke!("M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M12 7v5l3 2");
    PLAY = "legato-play": solid!("M7 4.5v15l12-7.5z");
    PAUSE = "legato-pause": solid!("M7 5h2.5v14H7z", "M14.5 5H17v14h-2.5z");
    NEXT = "legato-next": concat!(solid!("M5 5v14l10-7z"), stroke!("M19 5v14"));
    PREVIOUS = "legato-previous": concat!(solid!("M19 5v14L9 12z"), stroke!("M5 5v14"));
    SHUFFLE = "legato-shuffle": stroke!(
        "M2 18h1.4c1.3 0 2.5-.6 3.3-1.7l6.1-8.6c.7-1.1 2-1.7 3.3-1.7H22",
        "M18 2l4 4-4 4",
        "M2 6h1.9c1.5 0 2.9.9 3.6 2.2",
        "M22 18h-5.9c-1.3 0-2.6-.7-3.3-1.8l-.5-.8",
        "M18 14l4 4-4 4"
    );
    REPEAT = "legato-repeat": stroke!("M17 2l4 4-4 4", "M3 11v-1a4 4 0 0 1 4-4h14", "M7 22l-4-4 4-4", "M21 13v1a4 4 0 0 1-4 4H3");
    REPEAT_ONE = "legato-repeat-one": stroke!(
        "M17 2l4 4-4 4", "M3 11v-1a4 4 0 0 1 4-4h14", "M7 22l-4-4 4-4", "M21 13v1a4 4 0 0 1-4 4H3", "M11 10h1v4"
    );
    HEART = "legato-heart": stroke!(
        "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"
    );
    HEART_FULL = "legato-heart-full": solid!(
        "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"
    );
    HOME = "legato-home": stroke!("M3 10l9-7 9 7v10a2 2 0 0 1-2 2h-4v-7H9v7H5a2 2 0 0 1-2-2Z");
    SEARCH = "legato-search": stroke!("M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z", "M21 21l-4.3-4.3");
    LIBRARY = "legato-library": stroke!("M16 6l4 14", "M12 6v14", "M8 8v12", "M4 4v16");
    QUEUE = "legato-queue": stroke!("M21 15V6", "M18.5 18a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z", "M12 12H3", "M16 6H3", "M12 18H3");
    RADIO = "legato-radio": stroke!(
        "M4.9 19.1C1 15.2 1 8.8 4.9 4.9",
        "M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5",
        "M14 12a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
        "M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5",
        "M19.1 4.9C23 8.8 23 15.1 19.1 19"
    );
    VOLUME = "legato-volume": stroke!(
        "M11 5L6 9H3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h3l5 4z", "M16 9a5 5 0 0 1 0 6", "M19.4 18.4a9 9 0 0 0 0-12.8"
    );
    BACK = "legato-back": stroke!("M15 18l-6-6 6-6");
    NOTE = "legato-note": stroke!("M9 18V5l12-2v13", "M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z", "M21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z");
    HELP = "legato-help": stroke!("M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0Z", "M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3", "M12 17h.01");
    // The app's mark: a record's legato, spiralling out from the label.
    LEGATO = "legato-mark": stroke!("M12 11a2 2 0 0 1 4 0a4 4 0 0 1-8 0a6 6 0 0 1 12 0a8 8 0 0 1-16 0");
    DOWN = "legato-down": stroke!("M6 9l6 6 6-6");
    LYRICS = "legato-lyrics": stroke!("M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z", "M19 10v2a7 7 0 0 1-14 0v-2", "M12 19v3");
    SIGN_OUT = "legato-sign-out": stroke!("M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4", "M16 17l5-5-5-5", "M21 12H9");
    ADD_TO = "legato-add-to": stroke!("M11 12H3", "M16 6H3", "M16 18H3", "M18 9v6", "M21 12h-6");
    PLUS = "legato-plus": stroke!("M12 5v14", "M5 12h14");
    REMOVE = "legato-remove": stroke!("M18 6L6 18", "M6 6l12 12");
    // Six dots, the handle a row is dragged by.
    GRIP = "legato-grip": stroke!("M9 6h.01", "M15 6h.01", "M9 12h.01", "M15 12h.01", "M9 18h.01", "M15 18h.01");
    SETTINGS = "legato-settings": stroke!(
        "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z",
        "M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z"
    );
    USER = "legato-user": stroke!("M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2", "M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z");
}
