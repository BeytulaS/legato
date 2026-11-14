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
    CLOCK = "ytm-clock": stroke!("M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M12 7v5l3 2");
    PLAY = "ytm-play": solid!("M7 4.5v15l12-7.5z");
    PAUSE = "ytm-pause": solid!("M7 5h2.5v14H7z", "M14.5 5H17v14h-2.5z");
    NEXT = "ytm-next": concat!(solid!("M5 5v14l10-7z"), stroke!("M19 5v14"));
    PREVIOUS = "ytm-previous": concat!(solid!("M19 5v14L9 12z"), stroke!("M5 5v14"));
    SHUFFLE = "ytm-shuffle": stroke!(
        "M2 18h1.4c1.3 0 2.5-.6 3.3-1.7l6.1-8.6c.7-1.1 2-1.7 3.3-1.7H22",
        "M18 2l4 4-4 4",
        "M2 6h1.9c1.5 0 2.9.9 3.6 2.2",
        "M22 18h-5.9c-1.3 0-2.6-.7-3.3-1.8l-.5-.8",
        "M18 14l4 4-4 4"
    );
    REPEAT = "ytm-repeat": stroke!("M17 2l4 4-4 4", "M3 11v-1a4 4 0 0 1 4-4h14", "M7 22l-4-4 4-4", "M21 13v1a4 4 0 0 1-4 4H3");
    REPEAT_ONE = "ytm-repeat-one": stroke!(
        "M17 2l4 4-4 4", "M3 11v-1a4 4 0 0 1 4-4h14", "M7 22l-4-4 4-4", "M21 13v1a4 4 0 0 1-4 4H3", "M11 10h1v4"
    );
    HEART = "ytm-heart": stroke!(
        "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"
    );
    HEART_FULL = "ytm-heart-full": solid!(
        "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"
    );
    SEARCH = "ytm-search": stroke!("M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z", "M21 21l-4.3-4.3");
    LIBRARY = "ytm-library": stroke!("M16 6l4 14", "M12 6v14", "M8 8v12", "M4 4v16");
    QUEUE = "ytm-queue": stroke!("M21 15V6", "M18.5 18a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z", "M12 12H3", "M16 6H3", "M12 18H3");
    RADIO = "ytm-radio": stroke!(
        "M4.9 19.1C1 15.2 1 8.8 4.9 4.9",
        "M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5",
        "M14 12a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
        "M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5",
        "M19.1 4.9C23 8.8 23 15.1 19.1 19"
    );
    VOLUME = "ytm-volume": stroke!(
        "M11 5L6 9H3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h3l5 4z", "M16 9a5 5 0 0 1 0 6", "M19.4 18.4a9 9 0 0 0 0-12.8"
    );
    BACK = "ytm-back": stroke!("M15 18l-6-6 6-6");
    NOTE = "ytm-note": stroke!("M9 18V5l12-2v13", "M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z", "M21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z");
    HELP = "ytm-help": stroke!("M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0Z", "M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3", "M12 17h.01");
    USER = "ytm-user": stroke!("M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2", "M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z");
}
