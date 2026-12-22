// What the web app uses to talk to the desktop app. The web app describes its
// side in web/src/electron_bridge.ts of zulip/zulip. It got this name from
// zulip-desktop, and servers in use today depend on it.

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

type Listener = () => void;

export type ElectronBridge = {
    send_event: (event_name: string, ...args: unknown[]) => boolean;
    // The web app listens as soon as it starts.
    on_event: (event_name: string, listener: Listener) => void;
};

export function create_electron_bridge(): ElectronBridge {
    return {
        on_event() {
            // This app sends no events yet.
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
