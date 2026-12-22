// One line above whatever the window shows.

import {type TemplateResult, html, nothing} from "lit-html";

import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import {$t} from "./i18n.ts";
import {icon} from "./icons.ts";
import {display_url} from "./organization.ts";
import {redraw} from "./redraw.ts";

// These come back the next time that the app starts.
const dismissed_organization_ids = new Set<OrganizationId>();

export function notice(snapshot: Snapshot): TemplateResult | typeof nothing {
    // This is about one organization, so it belongs only above its page.
    return snapshot.view === "organization" ? outdated_server_notice(snapshot) : nothing;
}

function outdated_server_notice({
    organizations,
    active_organization_id,
}: Snapshot): TemplateResult | typeof nothing {
    const active = organizations.find((each) => each.organization_id === active_organization_id);
    if (
        active === undefined ||
        active.outdated_version === null ||
        active.connection.type === "loading" ||
        active.connection.type === "failed" ||
        dismissed_organization_ids.has(active.organization_id)
    ) {
        return nothing;
    }
    return html`<div class="notice" role="status">
        <p>
            ${$t(
                {
                    defaultMessage:
                        "{address} runs an outdated Zulip Server version {version}. It may not fully work in this app.",
                },
                {address: display_url(active.url), version: active.outdated_version},
            )}
        </p>
        ${close_button(() => {
            dismissed_organization_ids.add(active.organization_id);
            redraw();
        })}
    </div>`;
}

function close_button(on_click: () => void): TemplateResult {
    const label = $t({defaultMessage: "Close"});
    return html`<button
        type="button"
        class="notice-close"
        title=${label}
        aria-label=${label}
        @click=${on_click}
    >
        ${icon("close")}
    </button>`;
}
