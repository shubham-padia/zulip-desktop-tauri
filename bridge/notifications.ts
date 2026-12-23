import assert from "minimalistic-assert";

import type {PagePicture} from "../generated/PagePicture.ts";

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";
import {load_picture} from "./picture.ts";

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
    // The app doesn't know these yet, because their pictures are loading.
    readonly #waiting = new Set<number>();

    show(title: string, options: NotificationOptions, dispatch: Dispatch): NotificationData {
        // Notifications of an earlier page can still be on the screen, so a
        // counter would use their numbers again.
        const [number] = crypto.getRandomValues(new Uint32Array(1));
        assert(number !== undefined);
        const {body = "", dir = "auto", lang = "", tag = "", icon = ""} = options;
        const data: unknown = options.data;
        this.#dispatchers.set(number, dispatch);
        void log_failure(this.#send(number, title, body, icon));
        const close = (): void => {
            this.#close(number);
        };
        return {
            title,
            dir,
            lang,
            body,
            tag,
            icon,
            data,
            close,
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

    async #send(number: number, title: string, body: string, icon: string): Promise<void> {
        let picture: PagePicture | null = null;
        if (icon !== "") {
            this.#waiting.add(number);
            picture = await load_picture(icon);
            if (!this.#waiting.delete(number)) {
                return;
            }
        }
        await commands.show_notification(number, title, body, picture);
    }

    #close(number: number): void {
        if (this.#waiting.delete(number)) {
            this.closed(number);
        } else {
            void log_failure(commands.close_notification(number));
        }
    }
}
