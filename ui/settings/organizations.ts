// The settings section with the organizations that the user is connected to.

import {type TemplateResult, html, nothing} from "lit-html";
import {repeat} from "lit-html/directives/repeat.js";

import type {OrganizationSnapshot} from "../../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as actions from "../actions.ts";
import * as commands from "../commands.ts";
import * as connection_mark from "../connection_mark.ts";
import {$t} from "../i18n.ts";
import * as organization_ui from "../organization_ui.ts";

import {render_settings_icon} from "./icons.ts";
import type {Section} from "./setting_rows.ts";

export function build_organizations_section({organizations}: Snapshot): Section {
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
                            .map(
                                (each) =>
                                    `${organization_ui.get_display_name(each)} ${each.url} ${get_email(each)}`,
                            )
                            .join(" "),
                        content: render_organization_list(organizations),
                    },
                ],
            },
        ],
    };
}

function render_organization_list(organizations: OrganizationSnapshot[]): TemplateResult {
    return html`${
            organizations.length === 0
                ? html`<p>${$t({defaultMessage: "No organizations yet."})}</p>`
                : html`<ul class="organizations">
                      ${repeat(
                          organizations,
                          ({organization_id}) => organization_id,
                          render_organization_item,
                      )}
                  </ul>`
        }
        <div class="actions">
            <button
                type="button"
                class="button is-primary"
                @click=${() => {
                    actions.run_in_background(commands.show_view("add_organization"));
                }}
            >
                ${$t({defaultMessage: "Add organization"})}
            </button>
        </div>`;
}

// Only tells two accounts on one server apart, like the name of the user.
function get_email({account}: OrganizationSnapshot): string {
    return account?.type === "user" ? account.email : "";
}

function render_organization_item(organization: OrganizationSnapshot): TemplateResult {
    const {organization_id, url, can_disconnect} = organization;
    const name = organization_ui.get_display_name(organization);
    const email = get_email(organization);
    return html`<li>
        ${organization_ui.render_organization_icon(organization)}
        <div class="who">
            <b><bdi>${name}</bdi></b
            ><small>${organization_ui.get_display_url(url)}</small
            >${email === "" ? nothing : html`<small><bdi>${email}</bdi></small>`}${render_problem_line(organization)}
        </div>
        ${
            can_disconnect
                ? html`<button
                      type="button"
                      class="button"
                      aria-label=${$t({defaultMessage: "Disconnect {name}"}, {name})}
                      @click=${() => {
                          actions.run_in_background(
                              commands.disconnect_organization(organization_id),
                          );
                      }}
                  >
                      ${$t({defaultMessage: "Disconnect"})}
                  </button>`
                : html`<span class="lock"
                      >${render_settings_icon("lock")}${$t({
                          defaultMessage: "Added by your administrator",
                      })}</span
                  >`
        }
    </li>`;
}

function render_problem_line({connection}: OrganizationSnapshot): TemplateResult | typeof nothing {
    const mark = connection_mark.get_connection_mark(connection);
    if (mark === null) {
        return nothing;
    }
    const is_logged_out = connection.type === "logged_out";
    return html`<small class="problem ${is_logged_out ? "is-mild" : ""}"
        >${render_settings_icon(is_logged_out ? "log-in" : "circle-alert")}${mark.title}</small
    >`;
}
