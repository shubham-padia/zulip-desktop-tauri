// The commands of src-tauri/src/bridge.rs.

import {Channel, invoke} from "@tauri-apps/api/core";

import type {PageEvent} from "../generated/PageEvent.ts";
import type {PageMessage} from "../generated/PageMessage.ts";

export async function close_notification(number: number): Promise<void> {
    await invoke("close_notification", {number});
}

export async function connect_page(on_message: (message: PageMessage) => void): Promise<void> {
    await invoke("connect_page", {channel: new Channel(on_message)});
}

export async function report_page_event(event: PageEvent): Promise<void> {
    await invoke("report_page_event", {event});
}

export async function show_notification(
    number: number,
    title: string,
    body: string,
    picture: Uint8Array | undefined,
): Promise<void> {
    await invoke("show_notification", {
        number,
        title,
        body,
        picture: picture === undefined ? null : [...picture],
    });
}

export async function wait_for_login_token(key: Uint8Array): Promise<string> {
    return await invoke("wait_for_login_token", {key: [...key]});
}
