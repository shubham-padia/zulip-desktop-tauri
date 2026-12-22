// The settings section with the organizations that the user is connected to.

import {type TemplateResult, html, nothing} from "lit-html";
import {repeat} from "lit-html/directives/repeat.js";

import type {OrganizationSnapshot} from "../../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import {run} from "../actions.ts";
import * as commands from "../commands.ts";
import {connection_mark} from "../connection.ts";
import {$t} from "../i18n.ts";
import {display_name, display_url, organization_icon} from "../organization.ts";

import {settings_icon} from "./icons.ts";
import type {Section} from "./rows.ts";

export function organizations_section({organizations}: Snapshot): Section {
    const title = $t({defaultMessage: "Connected organizations"});
    return {
        section_id: "organizations",
        name: $t({defaultMessage: "Organizations"}),
        icon_name: "building-2",
        groups: [
            {
                title,
                rows: [
                    {
                        label: title,
                        search_text: organizations
                            .map((each) => `${display_name(each)} ${each.url} ${email_of(each)}`)
                            .join(" "),
                        content: organization_list(organizations),
                    },
                ],
            },
        ],
    };
}

function organization_list(organizations: OrganizationSnapshot[]): TemplateResult {
    return html`${
            organizations.length === 0
                ? html`<p>${$t({defaultMessage: "No organizations yet."})}</p>`
                : html`<ul class="organizations">
                      ${repeat(
                          organizations,
                          ({organization_id}) => organization_id,
                          organization_item,
                      )}
                  </ul>`
        }
        <div class="actions">
            <button
                type="button"
                class="button is-primary"
                @click=${() => {
                    run(commands.show_view("add_organization"));
                }}
            >
                ${$t({defaultMessage: "Add organization"})}
            </button>
        </div>`;
}

// Only tells two accounts on one server apart, like the name of the user.
function email_of({account}: OrganizationSnapshot): string {
    return account?.type === "user" ? account.email : "";
}

function organization_item(organization: OrganizationSnapshot): TemplateResult {
    const {organization_id, url, can_disconnect} = organization;
    const name = display_name(organization);
    const email = email_of(organization);
    return html`<li>
        ${organization_icon(organization)}
        <div class="who">
            <b><bdi>${name}</bdi></b
            ><small>${display_url(url)}</small
            >${email === "" ? nothing : html`<small><bdi>${email}</bdi></small>`}${problem(organization)}
        </div>
        ${
            can_disconnect
                ? html`<button
                      type="button"
                      class="button"
                      aria-label=${$t({defaultMessage: "Disconnect {name}"}, {name})}
                      @click=${() => {
                          run(commands.disconnect_organization(organization_id));
                      }}
                  >
                      ${$t({defaultMessage: "Disconnect"})}
                  </button>`
                : html`<span class="lock"
                      >${settings_icon("lock")}${$t({
                          defaultMessage: "Added by your administrator",
                      })}</span
                  >`
        }
    </li>`;
}

function problem({connection}: OrganizationSnapshot): TemplateResult | typeof nothing {
    const mark = connection_mark(connection);
    if (mark === null) {
        return nothing;
    }
    const is_logged_out = connection.type === "logged_out";
    return html`<small class="problem ${is_logged_out ? "is-mild" : ""}"
        >${settings_icon(is_logged_out ? "log-in" : "circle-alert")}${mark.title}</small
    >`;
}
