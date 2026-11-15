//! Changing the account's own playlists: adding songs, taking them out and moving them.
//!
//! `ytmapi-rs` can add and remove, but it can't move a song to the end of a playlist or say
//! whether an add was skipped as a duplicate, so every edit goes through one query here that
//! sends YouTube Music's own actions and reads its answer.
//!
//! A playlist holds each song as an entry with an id of its own (YouTube calls it the "set
//! video id"), so the same song can be in it twice. Removing and moving name the entry.

use std::borrow::Cow;

use serde_json::{Value, json};
use ytmapi_rs::auth::AuthToken;
use ytmapi_rs::parse::{ParseFrom, ProcessedResult};
use ytmapi_rs::query::{PostMethod, PostQuery, Query};

/// Some actions on one playlist, by its id without the `VL` that browsing it takes.
pub struct EditQuery {
    pub playlist: String,
    pub actions: Vec<Value>,
}

/// Never parsed: the answer is read with `raw_json_query`.
#[derive(Debug)]
pub struct Unparsed;

impl ParseFrom<EditQuery> for Unparsed {
    fn parse_from(_: ProcessedResult<EditQuery>) -> ytmapi_rs::Result<Self> {
        Ok(Unparsed)
    }
}

impl<A: AuthToken> Query<A> for EditQuery {
    type Output = Unparsed;
    type Method = PostMethod;
}

impl PostQuery for EditQuery {
    fn header(&self) -> serde_json::Map<String, Value> {
        let id = self.playlist.strip_prefix("VL").unwrap_or(&self.playlist);
        serde_json::Map::from_iter([("playlistId".to_string(), Value::from(id)), ("actions".to_string(), Value::from(self.actions.clone()))])
    }
    fn params(&self) -> Vec<(&str, Cow<'_, str>)> {
        Vec::new()
    }
    fn path(&self) -> &str {
        "browse/edit_playlist"
    }
}

/// Adds a song at the end. YouTube Music turns it down when the song is already there.
pub fn add(video: &str) -> Value {
    json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": video })
}

pub fn remove(entry: &str, video: &str) -> Value {
    json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": entry, "removedVideoId": video })
}

/// Moves an entry to just before another, or to the end when there is none after it.
pub fn move_before(entry: &str, before: Option<&str>) -> Value {
    let mut action = json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": entry });
    if let Some(before) = before {
        action["movedSetVideoIdSuccessor"] = Value::from(before);
    }
    action
}

/// What came of an edit.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// An add that changed nothing, because the song was already there.
    AlreadyThere,
    Failed,
}

pub fn outcome(answer: &Value) -> Outcome {
    if answer.get("status").and_then(Value::as_str) == Some("STATUS_SUCCEEDED") {
        return Outcome::Done;
    }
    // A duplicate is turned down with a toast offering to "Add anyway", which is another edit.
    let offers_again = answer.get("actions").is_some_and(|a| find(a, &mut |key, _| key == "playlistEditEndpoint"));
    if offers_again { Outcome::AlreadyThere } else { Outcome::Failed }
}

/// Whether a playlist's page is the editable one its owner sees.
pub fn editable(page: &Value) -> bool {
    find(page, &mut |key, _| key == "musicEditablePlaylistDetailHeaderRenderer")
}

/// Each song's video id and entry id, in the order a page of a playlist lists them.
pub fn entries(page: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    find(page, &mut |key, value| {
        if key == "musicResponsiveListItemRenderer" {
            let data = value.get("playlistItemData");
            let field = |name: &str| data.and_then(|d| d.get(name)).and_then(Value::as_str).map(str::to_string);
            if let (Some(video), Some(entry)) = (field("videoId"), field("playlistSetVideoId")) {
                found.push((video, entry));
            }
        }
        false
    });
    found
}

/// The playlists in a library page that the account owns, by id without `VL`: those its menu
/// offers to edit.
pub fn owned(library: &Value) -> Vec<String> {
    let mut found = Vec::new();
    find(library, &mut |key, value| {
        if key == "musicTwoRowItemRenderer" {
            let id = value.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(Value::as_str);
            let menu = value.pointer("/menu/menuRenderer/items");
            let edits = menu.is_some_and(|m| find(m, &mut |k, _| k == "playlistEditorEndpoint"));
            if let (Some(id), true) = (id, edits) {
                found.push(id.strip_prefix("VL").unwrap_or(id).to_string());
            }
        }
        false
    });
    found
}

/// Walks every object in `value` in document order, stopping when `visit` returns true.
/// Returns whether it stopped.
fn find(value: &Value, visit: &mut impl FnMut(&str, &Value) -> bool) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| visit(k, v) || find(v, visit)),
        Value::Array(items) => items.iter().any(|v| find(v, visit)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(video: &str, entry: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": { "playlistItemData": { "videoId": video, "playlistSetVideoId": entry } } })
    }

    #[test]
    fn reads_entries_in_order_and_whether_the_page_is_editable() {
        let page = json!({ "header": { "musicEditablePlaylistDetailHeaderRenderer": {} },
            "contents": [row("a", "1"), { "x": [row("b", "2")] }, row("a", "3")] });
        assert!(editable(&page));
        assert_eq!(entries(&page), [("a".into(), "1".into()), ("b".into(), "2".into()), ("a".into(), "3".into())]);
        assert!(!editable(&json!({ "header": { "musicResponsiveHeaderRenderer": {} } })));
    }

    #[test]
    fn owned_playlists_are_the_ones_offering_an_edit() {
        let card = |id: &str, edit: bool| {
            let item = if edit { json!({ "menuNavigationItemRenderer": { "navigationEndpoint": { "playlistEditorEndpoint": {} } } }) }
                else { json!({ "menuServiceItemRenderer": {} }) };
            json!({ "musicTwoRowItemRenderer": { "navigationEndpoint": { "browseEndpoint": { "browseId": id } }, "menu": { "menuRenderer": { "items": [item] } } } })
        };
        let page = json!({ "items": [card("VLLM", false), card("VLPLmine", true), card("VLPLtheirs", false)] });
        assert_eq!(owned(&page), ["PLmine"]);
    }

    #[test]
    fn an_add_turned_down_with_add_anyway_was_a_duplicate() {
        assert_eq!(outcome(&json!({ "status": "STATUS_SUCCEEDED" })), Outcome::Done);
        let toast = json!({ "status": "STATUS_FAILED", "actions": [{ "addToToastAction": { "item": { "notificationActionRenderer": {
            "actionButton": { "buttonRenderer": { "command": { "playlistEditEndpoint": { "actions": [] } } } } } } } }] });
        assert_eq!(outcome(&toast), Outcome::AlreadyThere);
        assert_eq!(outcome(&json!({ "status": "STATUS_FAILED" })), Outcome::Failed);
    }

    #[test]
    fn a_move_to_the_end_names_no_successor() {
        assert!(move_before("e", None).get("movedSetVideoIdSuccessor").is_none());
        assert_eq!(move_before("e", Some("f"))["movedSetVideoIdSuccessor"], "f");
        let q = EditQuery { playlist: "VLPLx".into(), actions: vec![] };
        assert_eq!(q.header()["playlistId"], "PLx");
    }
}
