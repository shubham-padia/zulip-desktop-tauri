import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import {$t} from "../i18n.ts";
import {type Platform, get_platform} from "../platform.ts";

import * as setting_rows from "./setting_rows.ts";
import type {Section} from "./setting_rows.ts";

export function build_notifications_section(settings: EffectiveSettings): Section {
    const do_not_disturb = $t({defaultMessage: "Do not disturb"});
    const badge_labels: Record<Platform, string> = {
        macos: $t({defaultMessage: "Show the unread count on the Dock icon"}),
        windows: $t({defaultMessage: "Show the unread count on the taskbar icon"}),
        linux: $t({defaultMessage: "Show the unread count on the app icon"}),
    };
    return {
        section_id: "notifications",
        name: $t({defaultMessage: "Notifications"}),
        icon_name: "bell",
        groups: [
            {
                title: do_not_disturb,
                is_title_hidden: true,
                rows: [
                    setting_rows.build_checkbox_row(settings, "do_not_disturb", {
                        label: do_not_disturb,
                        hint: $t({
                            defaultMessage:
                                "Stops notifications and their sounds from all organizations until you turn it off.",
                        }),
                    }),
                ],
            },
            {
                title: $t({defaultMessage: "Alerts"}),
                rows: [
                    setting_rows.build_checkbox_row(settings, "show_notifications", {
                        label: $t({defaultMessage: "Show desktop notifications"}),
                        value_while_do_not_disturb: false,
                    }),
                    setting_rows.build_checkbox_row(settings, "mute_sounds", {
                        label: $t({defaultMessage: "Mute notification sounds"}),
                        value_while_do_not_disturb: true,
                    }),
                ],
                note: $t({
                    defaultMessage:
                        "Choose which messages notify you in each organization's own settings.",
                }),
            },
            {
                title: $t({defaultMessage: "Unread messages"}),
                rows: [
                    setting_rows.build_checkbox_row(settings, "show_unread_badge", {
                        label: badge_labels[get_platform()],
                    }),
                    ...(get_platform() === "windows"
                        ? [
                              setting_rows.build_checkbox_row(settings, "flash_taskbar", {
                                  label: $t({defaultMessage: "Flash the taskbar for new messages"}),
                                  value_while_do_not_disturb: false,
                              }),
                          ]
                        : []),
                ],
            },
        ],
    };
}
