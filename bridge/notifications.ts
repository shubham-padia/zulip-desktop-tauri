import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

type Dispatch = (type: string, event_init: EventInit) => boolean;

// The web app copies these into a notification object of its own.
export type NotificationData = {
    title: string;
    dir: NotificationDirection;
    lang: string;
    body: string;
    tag: string;
    icon: string;
    data: unknown;
    close: () => void;
};

export class PageNotifications {
    readonly #dispatchers = new Map<number, Dispatch>();

    show(title: string, options: NotificationOptions, dispatch: Dispatch): NotificationData {
        // Notifications of an earlier page can still be on the screen, so a
        // counter would use their numbers again.
        const [number] = crypto.getRandomValues(new Uint32Array(1));
        const {body = "", dir = "auto", lang = "", tag = "", icon = ""} = options;
        const data: unknown = options.data;
        this.#dispatchers.set(number!, dispatch);
        void log_failure(commands.show_notification(number!, title, body));
        return {
            title,
            dir,
            lang,
            body,
            tag,
            icon,
            data,
            close() {
                void log_failure(commands.close_notification(number!));
            },
        };
    }

    clicked(number: number): void {
        this.#dispatchers.get(number)?.("click", {});
        this.closed(number);
    }

    closed(number: number): void {
        const dispatch = this.#dispatchers.get(number);
        this.#dispatchers.delete(number);
        dispatch?.("close", {});
    }
}
