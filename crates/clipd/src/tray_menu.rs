// SPDX-License-Identifier: GPL-3.0-or-later

//! `com.canonical.dbusmenu` export for the tray icon menu.
//!
//! The menu is static: open history, clear history (behind a submenu so one stray click
//! cannot wipe it) and quit the daemon.

use std::collections::HashMap;

use gio::prelude::*;
use glib::Variant;

pub const MENU_PATH: &str = "/MenuBar";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
const LAYOUT_REVISION: u32 = 1;
const ROOT_ID: i32 = 0;

pub(crate) const MENU_XML: &str = r#"<node>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="updatesNeeded" type="ai" direction="out"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
  </interface>
</node>"#;

/// What a menu entry does when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    OpenHistory,
    ClearHistory,
    Quit,
}

enum EntryKind {
    Item(Option<MenuAction>),
    Separator,
}

struct Entry {
    id: i32,
    parent: i32,
    label: &'static str,
    kind: EntryKind,
}

const ENTRIES: &[Entry] = &[
    Entry {
        id: 1,
        parent: ROOT_ID,
        label: "Mở lịch sử",
        kind: EntryKind::Item(Some(MenuAction::OpenHistory)),
    },
    Entry {
        id: 2,
        parent: ROOT_ID,
        label: "Xoá lịch sử",
        kind: EntryKind::Item(None),
    },
    Entry {
        id: 3,
        parent: 2,
        label: "Xoá tất cả (giữ mục đã pin)",
        kind: EntryKind::Item(Some(MenuAction::ClearHistory)),
    },
    Entry {
        id: 4,
        parent: ROOT_ID,
        label: "",
        kind: EntryKind::Separator,
    },
    Entry {
        id: 5,
        parent: ROOT_ID,
        label: "Thoát clipd",
        kind: EntryKind::Item(Some(MenuAction::Quit)),
    },
];

fn has_children(id: i32) -> bool {
    ENTRIES.iter().any(|e| e.parent == id)
}

/// dbusmenu properties of one entry; `None` for an unknown id.
fn entry_props(id: i32) -> Option<HashMap<String, Variant>> {
    let mut props = HashMap::new();
    if id != ROOT_ID {
        let entry = ENTRIES.iter().find(|e| e.id == id)?;
        match entry.kind {
            EntryKind::Separator => {
                props.insert("type".to_string(), "separator".to_variant());
            }
            EntryKind::Item(_) => {
                props.insert("label".to_string(), entry.label.to_variant());
            }
        }
    }
    if has_children(id) {
        props.insert("children-display".to_string(), "submenu".to_variant());
    }
    Some(props)
}

/// Build the `(ia{sv}av)` node for `id`, descending `depth` levels (`-1` = unlimited).
fn layout_node(id: i32, depth: i32) -> Option<Variant> {
    let props = entry_props(id)?;
    let children: Vec<Variant> = if depth == 0 {
        Vec::new()
    } else {
        ENTRIES
            .iter()
            .filter(|e| e.parent == id)
            .filter_map(|e| layout_node(e.id, depth - 1))
            .collect()
    };
    Some((id, props, children).to_variant())
}

fn action_for(id: i32) -> Option<MenuAction> {
    match ENTRIES.iter().find(|e| e.id == id)?.kind {
        EntryKind::Item(action) => action,
        EntryKind::Separator => None,
    }
}

fn dispatch_event(id: i32, event: &str, on_action: &dyn Fn(MenuAction)) {
    if event == "clicked" {
        if let Some(action) = action_for(id) {
            on_action(action);
        }
    }
}

pub(crate) fn menu_property(name: &str) -> Variant {
    match name {
        "Version" => 3u32.to_variant(),
        "TextDirection" => "ltr".to_variant(),
        "Status" => "normal".to_variant(),
        _ => Vec::<String>::new().to_variant(),
    }
}

fn handle_call(
    method: &str,
    params: &Variant,
    on_action: &dyn Fn(MenuAction),
) -> Result<Option<Variant>, String> {
    let bad_args = || format!("invalid arguments for {method}");
    match method {
        "GetLayout" => {
            let (parent, depth, _names) = params
                .get::<(i32, i32, Vec<String>)>()
                .ok_or_else(bad_args)?;
            let node = layout_node(parent, depth).ok_or_else(|| format!("unknown id {parent}"))?;
            Ok(Some(Variant::tuple_from_iter([
                LAYOUT_REVISION.to_variant(),
                node,
            ])))
        }
        "GetGroupProperties" => {
            let (ids, _names) = params
                .get::<(Vec<i32>, Vec<String>)>()
                .ok_or_else(bad_args)?;
            let found: Vec<(i32, HashMap<String, Variant>)> = ids
                .into_iter()
                .filter_map(|id| entry_props(id).map(|p| (id, p)))
                .collect();
            Ok(Some((found,).to_variant()))
        }
        "GetProperty" => {
            let (id, name) = params.get::<(i32, String)>().ok_or_else(bad_args)?;
            let value = entry_props(id)
                .and_then(|p| p.get(&name).cloned())
                .ok_or_else(|| format!("no property {name} on id {id}"))?;
            Ok(Some((value,).to_variant()))
        }
        "Event" => {
            let (id, event, _data, _ts) = params
                .get::<(i32, String, Variant, u32)>()
                .ok_or_else(bad_args)?;
            dispatch_event(id, &event, on_action);
            Ok(None)
        }
        "EventGroup" => {
            let (events,) = params
                .get::<(Vec<(i32, String, Variant, u32)>,)>()
                .ok_or_else(bad_args)?;
            let mut unknown = Vec::new();
            for (id, event, _data, _ts) in events {
                if entry_props(id).is_none() {
                    unknown.push(id);
                    continue;
                }
                dispatch_event(id, &event, on_action);
            }
            Ok(Some((unknown,).to_variant()))
        }
        "AboutToShow" => Ok(Some((false,).to_variant())),
        "AboutToShowGroup" => Ok(Some((Vec::<i32>::new(), Vec::<i32>::new()).to_variant())),
        _ => Err(format!("unknown method {method}")),
    }
}

/// Export the menu object at [`MENU_PATH`]; `on_action` runs for every clicked entry.
pub fn register(
    conn: &gio::DBusConnection,
    on_action: impl Fn(MenuAction) + 'static,
) -> Result<gio::RegistrationId, glib::Error> {
    let info = gio::DBusNodeInfo::for_xml(MENU_XML)?;
    let iface = info
        .lookup_interface(MENU_INTERFACE)
        .expect("menu XML declares the dbusmenu interface");
    conn.register_object(MENU_PATH, &iface)
        .method_call(move |_, _, _, _, method, params, invocation| {
            match handle_call(method, &params, &on_action) {
                Ok(reply) => invocation.return_value(reply.as_ref()),
                Err(msg) => {
                    invocation.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", &msg)
                }
            }
        })
        .property(|_, _, _, _, name| menu_property(name))
        .build()
}

/// `(name, signature)` of every `<property>` declared in introspection XML.
#[cfg(test)]
pub(crate) fn declared_properties(xml: &str) -> Vec<(String, String)> {
    xml.split("<property ")
        .skip(1)
        .map(|decl| {
            let attr = |key: &str| {
                decl.split(&format!("{key}=\""))
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
                    .expect("property attribute")
                    .to_string()
            };
            (attr("name"), attr("type"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn children(node: &Variant) -> Vec<Variant> {
        node.child_value(2)
            .iter()
            .map(|boxed| boxed.as_variant().expect("boxed child"))
            .collect()
    }

    #[test]
    fn root_layout_lists_top_level_entries_and_clear_submenu() {
        let root = layout_node(ROOT_ID, -1).unwrap();
        assert_eq!(root.type_().as_str(), "(ia{sv}av)");
        let ids: Vec<i32> = children(&root)
            .iter()
            .map(|c| c.child_value(0).get::<i32>().unwrap())
            .collect();
        assert_eq!(ids, vec![1, 2, 4, 5]);

        let clear = &children(&root)[1];
        let sub = children(clear);
        assert_eq!(sub.len(), 1);
        let label = glib::VariantDict::new(Some(&sub[0].child_value(1)))
            .lookup_value("label", None)
            .unwrap();
        assert_eq!(
            label.get::<String>().unwrap(),
            "Xoá tất cả (giữ mục đã pin)"
        );
    }

    #[test]
    fn zero_depth_returns_node_without_children() {
        let root = layout_node(ROOT_ID, 0).unwrap();
        assert!(children(&root).is_empty());
        assert!(layout_node(99, -1).is_none());
    }

    #[test]
    fn get_layout_reply_matches_declared_signature() {
        let params = (ROOT_ID, -1i32, Vec::<String>::new()).to_variant();
        let reply = handle_call("GetLayout", &params, &|_| {}).unwrap().unwrap();
        assert_eq!(reply.type_().as_str(), "(u(ia{sv}av))");
    }

    #[test]
    fn only_clicks_on_action_entries_trigger_actions() {
        let seen = RefCell::new(Vec::new());
        let record = |a: MenuAction| seen.borrow_mut().push(a);
        for id in [1, 2, 3, 4, 5] {
            let params = (id, "clicked", 0i32.to_variant(), 0u32).to_variant();
            handle_call("Event", &params, &record).unwrap();
        }
        let hovered = (1i32, "hovered", 0i32.to_variant(), 0u32).to_variant();
        handle_call("Event", &hovered, &record).unwrap();
        assert_eq!(
            *seen.borrow(),
            vec![
                MenuAction::OpenHistory,
                MenuAction::ClearHistory,
                MenuAction::Quit
            ]
        );
    }

    #[test]
    fn menu_properties_match_declared_types() {
        let info = gio::DBusNodeInfo::for_xml(MENU_XML).unwrap();
        let iface = info.lookup_interface(MENU_INTERFACE).unwrap();
        let props = declared_properties(MENU_XML);
        assert_eq!(props.len(), 4);
        for (name, signature) in props {
            assert!(iface.lookup_property(&name).is_some(), "{name}");
            assert_eq!(menu_property(&name).type_().as_str(), signature, "{name}");
        }
    }
}
