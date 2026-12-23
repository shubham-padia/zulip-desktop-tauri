// The commands of src-tauri/src/commands.rs.

import {Channel, invoke} from "@tauri-apps/api/core";

import type {DownloadsFolder} from "../generated/DownloadsFolder.ts";
import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {PageInsets} from "../generated/PageInsets.ts";
import type {ServerInfo} from "../generated/ServerInfo.ts";
import type {Settings} from "../generated/Settings.ts";
import type {Snapshot} from "../generated/Snapshot.ts";
import type {SpellingLanguages} from "../generated/SpellingLanguages.ts";
import type {Translation} from "../generated/Translation.ts";
import type {View} from "../generated/View.ts";

export async function subscribe(on_snapshot: (snapshot: Snapshot) => void): Promise<void> {
    await invoke("subscribe", {channel: new Channel(on_snapshot)});
}

export async function activate_organization(organization_id: OrganizationId): Promise<void> {
    await invoke("activate_organization", {organizationId: organization_id});
}

// Rejects with a FindOrganizationError.
export async function find_organization(address: string): Promise<ServerInfo> {
    return invoke("find_organization", {address});
}

// The address is what the user typed, as for add_organization.
export async function add_account(organization_id: string, address: string): Promise<void> {
    await invoke("add_account", {organizationId: organization_id, address});
}

// The address is what the user typed. If it is an invitation, this opens it.
export async function add_organization(info: ServerInfo, address: string): Promise<void> {
    await invoke("add_organization", {info, address});
}

// Lets a screen reader say a text, only on Linux.
export async function announce(text: string): Promise<void> {
    await invoke("announce", {text});
}

// A click gives this page the keyboard by itself.
export async function focus_shell(): Promise<void> {
    await invoke("focus_shell");
}

export async function focus_page(): Promise<void> {
    await invoke("focus_page");
}

// The user pressed a shortcut of the menu in the shell. The app itself looks
// which.
export async function follow_menu_keys(): Promise<void> {
    await invoke("follow_menu_keys");
}

// Shows the menu bar if the user has hidden it, or hides it again.
export async function show_menu_bar(): Promise<void> {
    await invoke("show_menu_bar");
}

// Moves it down the list, or up if the number is negative.
export async function move_organization(
    organization_id: OrganizationId,
    step_count: number,
): Promise<void> {
    await invoke("move_organization", {
        organizationId: organization_id,
        stepCount: step_count,
    });
}

// This asks the user first, so the organization can still be there afterwards.
export async function disconnect_organization(organization_id: OrganizationId): Promise<void> {
    await invoke("disconnect_organization", {organizationId: organization_id});
}

// The position is in the window. Without one, the menu opens at the mouse pointer.
export async function open_organization_menu(
    organization_id: OrganizationId,
    is_from_mouse: boolean,
    device_pixel_ratio: number,
    position: [number, number] | null,
): Promise<void> {
    await invoke("open_organization_menu", {
        organizationId: organization_id,
        isFromMouse: is_from_mouse,
        devicePixelRatio: device_pixel_ratio,
        position,
    });
}

export async function reload_page(organization_id: OrganizationId): Promise<void> {
    await invoke("reload_page", {organizationId: organization_id});
}

export async function go_back(organization_id: OrganizationId): Promise<void> {
    await invoke("go_back", {organizationId: organization_id});
}

// Without an organization, this tries every one that has a problem.
export async function retry_connection(organization_id: OrganizationId | null): Promise<void> {
    await invoke("retry_connection", {organizationId: organization_id});
}

// Opens the settings that belong to the organization, and not to this app.
export async function open_organization_settings(organization_id: OrganizationId): Promise<void> {
    await invoke("open_organization_settings", {organizationId: organization_id});
}

export async function show_view(view: View): Promise<void> {
    await invoke("show_view", {view});
}

export async function change_setting<Name extends keyof Settings>(
    name: Name,
    value: Settings[Name],
): Promise<void> {
    await invoke("change_setting", {name, value});
}

// Changes all of these settings, or none of them.
export async function change_settings(values: Partial<Settings>): Promise<void> {
    await invoke("change_settings", {values});
}

// The other commands that can fail reject with this.
export type {StateError} from "../generated/StateError.ts";

// If a change can't be saved, the snapshot has a save_error.
export async function retry_unsaved_change(): Promise<void> {
    await invoke("retry_unsaved_change");
}

export async function dismiss_unsaved_change(): Promise<void> {
    await invoke("dismiss_unsaved_change");
}

// Asks the user for a folder. Nothing changes if they cancel.
export async function choose_downloads_folder(): Promise<void> {
    await invoke("choose_downloads_folder");
}

// Null if the system has no folder for downloads.
export async function find_downloads_folder(): Promise<DownloadsFolder | null> {
    return await invoke("find_downloads_folder");
}

// Asks the user for a CSS file. Nothing changes if they cancel.
export async function choose_custom_css_file(): Promise<void> {
    await invoke("choose_custom_css_file");
}

export async function is_custom_css_file_missing(): Promise<boolean> {
    return await invoke("is_custom_css_file_missing");
}

// Saves a file with the logs with the user's downloads. Returns whether that
// worked.
export async function save_logs(): Promise<boolean> {
    return await invoke("save_logs");
}

// Shows the last saved file in its folder.
export async function show_saved_logs(): Promise<void> {
    await invoke("show_saved_logs");
}

// Asks the user in a dialog, and then deletes everything that the app saved.
export async function reset_app(): Promise<void> {
    await invoke("reset_app");
}

// Call this again when the setting for the language changes.
export async function get_translation(): Promise<Translation> {
    return await invoke("get_translation");
}

// The codes of all languages that the app has, such as "zh-Hans".
export async function list_languages(): Promise<string[]> {
    return await invoke("list_languages");
}

// The languages for the setting `spelling_languages`. Call this again when that
// setting changes.
export async function list_spelling_languages(): Promise<SpellingLanguages> {
    return await invoke("list_spelling_languages");
}

export async function restart(): Promise<void> {
    await invoke("restart");
}

export async function place_page(
    insets: PageInsets | null,
    device_pixel_ratio: number,
): Promise<void> {
    await invoke("place_page", {insets, devicePixelRatio: device_pixel_ratio});
}

// The snapshot's `update` says how the check goes.
export async function check_for_updates(): Promise<void> {
    await invoke("check_for_updates");
}

export async function download_update(): Promise<void> {
    await invoke("download_update");
}

export async function restart_to_update(): Promise<void> {
    await invoke("restart_to_update");
}
