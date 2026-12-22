// How an organization is shown in every part of the app.

import {type TemplateResult, html} from "lit-html";

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";

import default_icon_url from "./images/zulip-icon-square.svg";
import {redraw} from "./redraw.ts";

const broken_icon_urls = new Set<string>();

export function organization_icon({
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
