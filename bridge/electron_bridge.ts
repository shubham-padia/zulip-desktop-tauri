// What the web app uses to talk to the desktop app. The web app describes its
// side in web/src/electron_bridge.ts of zulip/zulip. It got this name from
// zulip-desktop, and servers in use today depend on it.

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";
import {receive_drop} from "./drops.ts";
import {type NotificationData, PageNotifications} from "./notifications.ts";
import * as pasted_picture from "./pasted_picture.ts";
import * as sounds from "./sounds.ts";

type Listener = () => void;

export type ElectronBridge = {
    send_event: (event_name: string, ...args: unknown[]) => boolean;
    // The web app listens as soon as it starts.
    on_event: (event_name: string, listener: Listener) => void;
    new_notification: (
        title: string,
        options: NotificationOptions,
        dispatch: (type: string, event_init: EventInit) => boolean,
    ) => NotificationData;
    // For a login in the user's browser: a key to encrypt the login token with,
    // and the token once the user has copied it.
    decrypt_clipboard: (version: number) => {
        version: number;
        key: Uint8Array;
        pasted: Promise<string>;
    };
    // Undefined if the app can't tell. The web app then decides by itself.
    readonly get_idle_on_system: (() => boolean) | undefined;
};

export function create_electron_bridge(): ElectronBridge {
    let is_idle: boolean | undefined;
    const listeners: {event_name: string; listener: Listener}[] = [];
    const notifications = new PageNotifications();

    const connected = commands.connect_page((message) => {
        switch (message.type) {
            case "activity":
                is_idle = message.is_idle;
                break;
            case "event":
                for (const {event_name, listener} of listeners) {
                    if (event_name === message.name) {
                        listener();
                    }
                }
                break;
            case "files_dropped":
                receive_drop(message.key, message);
                break;
            case "files_pasted":
                pasted_picture.receive_pasted_files(message.key);
                break;
            case "notification_clicked":
                notifications.clicked(message.number);
                break;
            case "notification_closed":
                notifications.closed(message.number);
                break;
            case "sounds":
                sounds.mute_notification_sounds(message.are_muted);
                break;
        }
    });
    void log_failure(connected);

    return {
        decrypt_clipboard() {
            // A token works once. With a new key each time, one that is still on
            // the clipboard is not mistaken for the next.
            const key = crypto.getRandomValues(new Uint8Array(32));
            return {version: 1, key, pasted: commands.wait_for_login_token(key)};
        },

        get get_idle_on_system() {
            const value = is_idle;
            return value === undefined ? undefined : () => value;
        },

        new_notification: (title, options, dispatch) =>
            notifications.show(title, options, dispatch),

        on_event(event_name, listener) {
            listeners.push({event_name, listener});
        },

        send_event(event_name, value) {
            if (event_name === "total_unread_count" && typeof value === "number") {
                void log_failure(commands.report_page_event({type: "unread_count", count: value}));
            } else if (event_name === "realm_name" && typeof value === "string") {
                void log_failure(commands.report_page_event({type: "name", name: value}));
            } else if (event_name === "realm_icon_url" && typeof value === "string") {
                void log_failure(commands.report_page_event({type: "icon_url", url: value}));
            }
            return true;
        },
    };
}
