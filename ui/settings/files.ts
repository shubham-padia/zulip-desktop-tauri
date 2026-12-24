import {html} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import {run_in_background} from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";

import {Answer} from "./answer.ts";
import {
    type Row,
    type Section,
    build_checkbox_row,
    build_setting_row,
    get_description_ids,
} from "./setting_rows.ts";
import {settings_state} from "./settings_state.ts";

const downloads_folder = new Answer(async () => commands.find_downloads_folder());

export function build_files_section(settings: EffectiveSettings): Section {
    return {
        section_id: "files",
        name: $t({defaultMessage: "Files"}),
        icon_name: "download",
        groups: [
            {
                title: $t({defaultMessage: "Downloads"}),
                rows: [
                    build_downloads_folder_row(settings),
                    build_checkbox_row(settings, "ask_where_to_save", {
                        label: $t({defaultMessage: "Ask where to save each file"}),
                    }),
                ],
            },
        ],
    };
}

async function choose_downloads_folder(): Promise<void> {
    await commands.choose_downloads_folder();
    // The user can choose the same folder again, once it is back.
    downloads_folder.ask_again();
}

function describe_folder_problem({is_locked}: {is_locked: boolean}): string {
    return is_locked
        ? $t({
              defaultMessage:
                  "Zulip can't save to this folder, so files are saved to your downloads folder.",
          })
        : $t({
              defaultMessage:
                  "Zulip can't save to this folder. Files are saved to your downloads folder until you choose another.",
          });
}

function build_downloads_folder_row({settings, locked}: EffectiveSettings): Row {
    const id = "setting-downloads_folder";
    // A disk can come and go, which no snapshot tells.
    const folder = downloads_folder.get(
        JSON.stringify([settings_state.visit, settings.downloads_folder]),
    );
    const is_locked = locked.includes("downloads_folder");
    const error = folder?.is_missing ? describe_folder_problem({is_locked}) : undefined;
    const button_label = $t({defaultMessage: "Change the downloads folder"});
    return build_setting_row({
        id,
        label: $t({defaultMessage: "Save files to"}),
        // Nothing else in the row says "folder".
        search_text: button_label,
        error,
        is_locked,
        control: html`<span class="path" id="${id}-path"
                ><bdi>${settings.downloads_folder ?? folder?.path}</bdi></span
            ><button
                type="button"
                class="button"
                aria-label=${button_label}
                aria-describedby=${ifDefined(get_description_ids(id, {error, has_path: true, is_locked}))}
                ?disabled=${is_locked}
                @click=${() => {
                    run_in_background(choose_downloads_folder());
                }}
            >
                ${$t({defaultMessage: "Change"})}
            </button>`,
    });
}
