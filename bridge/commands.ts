// The commands of src-tauri/src/bridge.rs.

import {Channel, invoke} from "@tauri-apps/api/core";

import type {PageEvent} from "../generated/PageEvent.ts";
import type {PageMessage} from "../generated/PageMessage.ts";
import type {PagePicture} from "../generated/PagePicture.ts";

export async function close_notification(number: number): Promise<void> {
    await invoke("close_notification", {number});
}

export async function connect_page(on_message: (message: PageMessage) => void): Promise<void> {
    await invoke("connect_page", {channel: new Channel(on_message)});
}

// Returns whether there are files. If the user agrees, a message with their key
// also comes.
export async function offer_pasted_files(): Promise<boolean> {
    return await invoke("offer_pasted_files");
}

// The file is empty if there is no picture.
export async function read_pasted_picture(): Promise<ArrayBuffer> {
    return await invoke("read_pasted_picture");
}

export async function report_page_event(event: PageEvent): Promise<void> {
    await invoke("report_page_event", {event});
}

export async function show_notification(
    number: number,
    title: string,
    body: string,
    picture: PagePicture | null,
): Promise<void> {
    await invoke("show_notification", {number, title, body, picture});
}

export async function wait_for_login_token(key: Uint8Array): Promise<string> {
    return await invoke("wait_for_login_token", {key: [...key]});
}
