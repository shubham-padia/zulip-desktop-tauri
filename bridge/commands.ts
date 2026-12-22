// The commands of src-tauri/src/bridge.rs.

import {invoke} from "@tauri-apps/api/core";

import type {PageEvent} from "../generated/PageEvent.ts";

export async function report_page_event(event: PageEvent): Promise<void> {
    await invoke("report_page_event", {event});
}
