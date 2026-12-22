import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import {$t} from "../i18n.ts";

import {type Section, checkbox_row} from "./rows.ts";

export function files_section(settings: EffectiveSettings): Section {
    return {
        section_id: "files",
        name: $t({defaultMessage: "Files"}),
        icon_name: "download",
        groups: [
            {
                title: $t({defaultMessage: "Downloads"}),
                rows: [
                    checkbox_row(settings, "ask_where_to_save", {
                        label: $t({defaultMessage: "Ask where to save each file"}),
                    }),
                ],
            },
        ],
    };
}
