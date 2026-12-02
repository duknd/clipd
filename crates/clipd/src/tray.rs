// SPDX-License-Identifier: GPL-3.0-or-later

//! StatusNotifierItem tray icon for KDE Plasma, waybar and other SNI hosts.
//!
//! On GNOME the clipd Shell extension draws its own top bar button, so the item is only
//! published while a `StatusNotifierWatcher` exists and the extension is absent.
//!
//! The item lives on a private bus connection. Hosts such as the GNOME AppIndicator
//! extension track an item by the unique name of the connection that registered it, so
//! releasing the well-known name does not remove the icon; closing the connection does.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gio::prelude::*;
use glib::variant::ObjectPath;
use glib::Variant;

use crate::tray_menu::{self, MenuAction};

const ITEM_PATH: &str = "/StatusNotifierItem";
const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
/// Bus name owned by the clipd GNOME Shell extension, which shows its own indicator.
const GNOME_EXTENSION_NAME: &str = "io.github.duknd.Clipd.Shell";
const ICON_NAME: &str = "io.github.duknd.Clipd-symbolic";
/// At login and screen unlock GNOME enables the AppIndicator extension a moment before the
/// clipd extension; waiting this long before publishing avoids a second, short-lived icon.
const PUBLISH_DELAY: Duration = Duration::from_secs(1);

pub(crate) const ITEM_XML: &str = r#"<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="OverlayIconName" type="s" access="read"/>
    <property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="AttentionIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionMovieName" type="s" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <method name="ProvideXdgActivationToken">
      <arg name="token" type="s" direction="in"/>
    </method>
  </interface>
</node>"#;

/// A published item: a private connection that owns the item name and exports the objects.
struct Published {
    conn: gio::DBusConnection,
    owner: gio::OwnerId,
}

struct Tray {
    app: gio::Application,
    bus_name: String,
    published: RefCell<Option<Published>>,
    /// A delayed publish is pending.
    publishing: Cell<bool>,
    watcher_up: Cell<bool>,
    extension_up: Cell<bool>,
    /// XDG activation token a host hands over right before `Activate` or a menu click.
    activation_token: RefCell<Option<String>>,
}

impl Tray {
    /// Show the item only when a host can show it and the GNOME extension does not.
    fn wanted(&self) -> bool {
        self.watcher_up.get() && !self.extension_up.get()
    }

    fn sync(self: &Rc<Self>) {
        if !self.wanted() {
            self.unpublish();
            return;
        }
        if self.published.borrow().is_some() || self.publishing.replace(true) {
            return;
        }
        let tray = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(PUBLISH_DELAY).await;
            // State may change while waiting or connecting; publish() re-checks it.
            if let Err(err) = tray.publish().await {
                log::warn!("tray icon: {err}");
            }
            tray.publishing.set(false);
        });
    }

    async fn publish(self: &Rc<Self>) -> Result<(), glib::Error> {
        if !self.wanted() {
            return Ok(());
        }
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        let conn = gio::DBusConnection::for_address_future(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await?;
        if !self.wanted() {
            close(&conn);
            return Ok(());
        }
        let menu_tray = self.clone();
        let exported = register_item(self, &conn)
            .and_then(|_| tray_menu::register(&conn, move |action| menu_tray.run(action)));
        if let Err(err) = exported {
            close(&conn);
            return Err(err);
        }
        let bus_name = self.bus_name.clone();
        let owner = gio::bus_own_name_on_connection(
            &conn,
            &self.bus_name,
            gio::BusNameOwnerFlags::DO_NOT_QUEUE,
            move |conn, _| register_with_watcher(&conn, &bus_name),
            |_, name| log::warn!("tray icon: could not own bus name {name}"),
        );
        *self.published.borrow_mut() = Some(Published { conn, owner });
        Ok(())
    }

    fn unpublish(&self) {
        if let Some(Published { conn, owner }) = self.published.take() {
            gio::bus_unown_name(owner);
            close(&conn);
        }
    }

    /// Run a tray action after the D-Bus reply has been sent.
    fn run(&self, action: MenuAction) {
        let app = self.app.clone();
        let token = self.activation_token.take().unwrap_or_default();
        glib::idle_add_local_once(move || match action {
            MenuAction::OpenHistory => app.activate_action("toggle", Some(&token.to_variant())),
            MenuAction::ClearHistory => app.activate_action("clear", None),
            MenuAction::Quit => app.quit(),
        });
    }
}

pub(crate) fn item_property(name: &str) -> Variant {
    let no_pixmaps: Vec<(i32, i32, Vec<u8>)> = Vec::new();
    match name {
        "Category" => "ApplicationStatus".to_variant(),
        "Id" | "Title" => "clipd".to_variant(),
        "Status" => "Active".to_variant(),
        "WindowId" => 0i32.to_variant(),
        "IconName" => ICON_NAME.to_variant(),
        "IconPixmap" | "OverlayIconPixmap" | "AttentionIconPixmap" => no_pixmaps.to_variant(),
        "ToolTip" => (
            String::new(),
            no_pixmaps,
            "clipd".to_string(),
            "Lịch sử clipboard".to_string(),
        )
            .to_variant(),
        "ItemIsMenu" => true.to_variant(),
        "Menu" => ObjectPath::try_from(tray_menu::MENU_PATH)
            .expect("valid menu object path")
            .to_variant(),
        // IconThemePath, OverlayIconName, AttentionIconName, AttentionMovieName
        _ => "".to_variant(),
    }
}

fn register_with_watcher(conn: &gio::DBusConnection, bus_name: &str) {
    conn.call(
        Some(WATCHER_NAME),
        WATCHER_PATH,
        WATCHER_NAME,
        "RegisterStatusNotifierItem",
        Some(&(bus_name,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        |res| {
            if let Err(err) = res {
                log::warn!("tray icon: StatusNotifierWatcher registration failed: {err}");
            }
        },
    );
}

/// Closing the private connection drops its unique name, which every host treats as
/// the item going away.
fn close(conn: &gio::DBusConnection) {
    conn.close(gio::Cancellable::NONE, |res| {
        if let Err(err) = res {
            log::warn!("tray icon: closing the item connection failed: {err}");
        }
    });
}

fn register_item(
    tray: &Rc<Tray>,
    conn: &gio::DBusConnection,
) -> Result<gio::RegistrationId, glib::Error> {
    let info = gio::DBusNodeInfo::for_xml(ITEM_XML)?;
    let iface = info
        .lookup_interface(ITEM_INTERFACE)
        .expect("item XML declares the StatusNotifierItem interface");
    let handler = tray.clone();
    conn.register_object(ITEM_PATH, &iface)
        .method_call(move |_, _, _, _, method, params, invocation| {
            match method {
                "Activate" | "SecondaryActivate" => handler.run(MenuAction::OpenHistory),
                "ProvideXdgActivationToken" => {
                    *handler.activation_token.borrow_mut() =
                        params.get::<(String,)>().map(|(token,)| token);
                }
                // ContextMenu / Scroll: hosts render the exported menu themselves.
                _ => {}
            }
            invocation.return_value(None);
        })
        .property(|_, _, _, _, name| item_property(name))
        .build()
}

/// Watch the StatusNotifierWatcher and the GNOME extension on the application's bus
/// connection and publish the tray item while it is wanted.
pub fn start(app: &gio::Application) {
    let Some(conn) = app.dbus_connection() else {
        log::warn!("tray icon disabled: no session bus connection");
        return;
    };
    let tray = Rc::new(Tray {
        app: app.clone(),
        bus_name: format!("org.kde.StatusNotifierItem-{}-1", std::process::id()),
        published: RefCell::new(None),
        publishing: Cell::new(false),
        watcher_up: Cell::new(false),
        extension_up: Cell::new(false),
        activation_token: RefCell::new(None),
    });

    // A restarted watcher forgets items: it vanishes first, which unpublishes, and the
    // item is published again on a fresh connection when it comes back.
    let (appeared, vanished) = (tray.clone(), tray.clone());
    gio::bus_watch_name_on_connection(
        &conn,
        WATCHER_NAME,
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            appeared.watcher_up.set(true);
            appeared.sync();
        },
        move |_, _| {
            vanished.watcher_up.set(false);
            vanished.sync();
        },
    );

    let (appeared, vanished) = (tray.clone(), tray);
    gio::bus_watch_name_on_connection(
        &conn,
        GNOME_EXTENSION_NAME,
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            appeared.extension_up.set(true);
            appeared.sync();
        },
        move |_, _| {
            vanished.extension_up.set(false);
            vanished.sync();
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray_menu::declared_properties;

    #[test]
    fn item_properties_match_declared_types() {
        let info = gio::DBusNodeInfo::for_xml(ITEM_XML).unwrap();
        let iface = info.lookup_interface(ITEM_INTERFACE).unwrap();
        let props = declared_properties(ITEM_XML);
        assert_eq!(props.len(), 16);
        for (name, signature) in props {
            assert!(iface.lookup_property(&name).is_some(), "{name}");
            assert_eq!(item_property(&name).type_().as_str(), signature, "{name}");
        }
    }

    #[test]
    fn item_points_hosts_at_exported_menu() {
        assert!(item_property("ItemIsMenu").get::<bool>().unwrap());
        assert_eq!(item_property("Menu").str(), Some(tray_menu::MENU_PATH));
        assert_eq!(item_property("IconName").str(), Some(ICON_NAME));
    }
}
