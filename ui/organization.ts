// How an organization is shown in every part of the app.

import {type TemplateResult, html} from "lit-html";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {ServerUrl} from "../generated/ServerUrl.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {$t} from "./i18n.ts";
import default_icon_url from "./images/zulip-icon-square.svg";
import {redraw} from "./redraw.ts";

export function get_active_organization({
    organizations,
    active_organization_id,
}: Snapshot): OrganizationSnapshot | undefined {
    return organizations.find((each) => each.organization_id === active_organization_id);
}

// The name, with the user if they have another account there. `get_display_name` in
// `src-tauri/src/i18n.rs` does the same.
export function get_display_name({name, account}: OrganizationSnapshot): string {
    if (account?.type === "user") {
        return $t({defaultMessage: "{name} ({user})"}, {name, user: account.name});
    }
    // The server may be down, so the app doesn't guess.
    return account?.type === "logged_out"
        ? $t({defaultMessage: "{name} (not logged in)"}, {name})
        : name;
}

// Nearly every address starts with https://, so only the others show it.
export function get_display_url(url: ServerUrl): string {
    return url.replace(/^https:\/\//, "");
}

const broken_icon_urls = new Set<string>();

// The network is back, so every icon is worth another try.
export function forget_broken_icons(): void {
    broken_icon_urls.clear();
}

// An organization that connects again may also have its icon again.
export function forget_icons_of_changed(
    before: OrganizationSnapshot[],
    after: OrganizationSnapshot[],
): void {
    for (const {organization_id, icon_url, connection} of after) {
        const old = before.find((each) => each.organization_id === organization_id);
        if (icon_url !== null && old?.connection.type !== connection.type) {
            broken_icon_urls.delete(icon_url);
        }
    }
}

export function render_organization_icon({
    icon_url,
}: Pick<OrganizationSnapshot, "icon_url">): TemplateResult {
    const is_usable = icon_url !== null && !broken_icon_urls.has(icon_url);
    return html`<img
        class="org-icon"
        src=${is_usable ? icon_url : default_icon_url}
        alt=""
        draggable="false"
        @error=${() => {
            // The default icon can fail too, but there is no other one.
            if (is_usable) {
                broken_icon_urls.add(icon_url);
                redraw();
            }
        }}
    />`;
}
