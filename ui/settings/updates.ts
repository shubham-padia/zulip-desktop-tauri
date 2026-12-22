import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import {change_setting, change_settings, run} from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";

import {type Row, type Section, checkbox_row, result_text} from "./rows.ts";

const DOWNLOAD_URL = "https://zulip.com/apps/";

export function updates_section(snapshot: Snapshot): Section {
    const {settings, update, updated_by_package_manager} = snapshot;
    const title = $t({defaultMessage: "Updates"});
    // A copy that a developer built never looks for updates.
    const can_update = update.kind !== "unavailable";
    return {
        section_id: "updates",
        name: title,
        icon_name: "refresh-cw",
        groups: [
            {
                title,
                is_title_hidden: true,
                rows: [
                    version_row(snapshot),
                    ...(can_update
                        ? [
                              checkbox_row(settings, "update_automatically", {
                                  label: updated_by_package_manager
                                      ? $t({defaultMessage: "Tell me about new versions"})
                                      : $t({defaultMessage: "Install updates automatically"}),
                                  on_change(is_on) {
                                      turn_updates(settings, is_on);
                                  },
                              }),
                              checkbox_row(settings, "install_beta_updates", {
                                  label: $t({defaultMessage: "Get beta versions"}),
                                  hint: $t({
                                      defaultMessage: "New features sooner, with more bugs.",
                                  }),
                                  is_available: settings.settings.update_automatically,
                              }),
                          ]
                        : []),
                ],
            },
        ],
    };
}

function version_row({update, app_version, updated_by_package_manager}: Snapshot): Row {
    const label = $t({defaultMessage: "Zulip {version}"}, {version: app_version});
    const has_failed = update.kind === "failed" || update.kind === "download_failed";
    return {
        label,
        content: html`<div class="setting">
            <div class="label">${label}</div>
            ${
                update.kind === "unavailable"
                    ? nothing
                    : html`<div class="control">
                          ${action_button(update, updated_by_package_manager)}${result_text(
                              status_text(update, updated_by_package_manager),
                              {is_failed: has_failed},
                          )}
                      </div>`
            }${
                has_failed
                    ? html`<p class="below">
                          <a href=${DOWNLOAD_URL} target="_blank" rel="noreferrer"
                              >${$t({defaultMessage: "Download Zulip from zulip.com"})}</a
                          >
                      </p>`
                    : nothing
            }
        </div>`,
    };
}

// One button for all of the steps, so that it keeps the focus.
function action_button(
    update: Snapshot["update"],
    updated_by_package_manager: boolean,
): TemplateResult {
    const is_ready = update.kind === "ready";
    const is_busy = update.kind === "checking" || update.kind === "downloading";
    const {name, start} = next_step(update, updated_by_package_manager);
    return html`<button
        type="button"
        class="button ${is_ready ? "is-primary" : ""}"
        aria-disabled=${ifDefined(is_busy ? "true" : undefined)}
        @click=${() => {
            if (!is_busy) {
                run(start());
            }
        }}
    >
        ${name}
    </button>`;
}

function next_step(
    update: Snapshot["update"],
    updated_by_package_manager: boolean,
): {name: string; start: () => Promise<void>} {
    if (update.kind === "ready") {
        return {
            name: $t({defaultMessage: "Install and restart"}),
            start: commands.restart_to_update,
        };
    }
    if (update.kind === "download_failed") {
        return {name: $t({defaultMessage: "Try again"}), start: commands.download_update};
    }
    if (update.kind === "available" && !updated_by_package_manager) {
        return {name: $t({defaultMessage: "Download"}), start: commands.download_update};
    }
    return {name: $t({defaultMessage: "Check for updates"}), start: commands.check_for_updates};
}

function turn_updates({locked}: EffectiveSettings, is_on: boolean): void {
    // Beta versions show as off without the updates. They stay off when the
    // user turns the updates on again.
    if (is_on || locked.includes("install_beta_updates")) {
        change_setting("update_automatically", is_on);
    } else {
        change_settings({update_automatically: false, install_beta_updates: false});
    }
}

function status_text(update: Snapshot["update"], updated_by_package_manager: boolean): string {
    switch (update.kind) {
        case "idle":
            return updated_by_package_manager
                ? $t({defaultMessage: "Your package manager updates Zulip."})
                : "";
        case "checking":
            return $t({defaultMessage: "Checking for updates…"});
        case "up_to_date":
            return $t({defaultMessage: "You have the latest version."});
        case "failed":
            return update.is_offline
                ? $t({
                      defaultMessage:
                          "Couldn't check for updates. Check your internet connection, then try again.",
                  })
                : $t({defaultMessage: "Couldn't check for updates."});
        case "available":
            return updated_by_package_manager
                ? $t(
                      {
                          defaultMessage:
                              "Zulip {version} is available. Update it with your package manager.",
                      },
                      {version: update.version},
                  )
                : $t({defaultMessage: "Zulip {version} is available."}, {version: update.version});
        case "downloading":
            return $t({defaultMessage: "Downloading Zulip {version}…"}, {version: update.version});
        case "download_failed":
            return update.is_offline
                ? $t(
                      {
                          defaultMessage:
                              "Couldn't download Zulip {version}. Check your internet connection, then try again.",
                      },
                      {version: update.version},
                  )
                : $t(
                      {defaultMessage: "Couldn't download Zulip {version}."},
                      {version: update.version},
                  );
        case "ready":
            return $t(
                {defaultMessage: "Zulip {version} is ready to install."},
                {version: update.version},
            );
        default:
            return "";
    }
}
