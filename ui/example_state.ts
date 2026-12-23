// State for tests.

import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

export function example_organization(name: string): OrganizationSnapshot {
    return {
        organization_id: `id-of-${name}`,
        name,
        account: null,
        url: `https://${name}.test`,
        icon_url: null,
        unread_count: 0,
        connection: {type: "connected"},
        is_loading: false,
        can_go_back: false,
        outdated_version: null,
        can_disconnect: true,
    };
}

// The first organization is active.
export function example_snapshot(...organizations: OrganizationSnapshot[]): Snapshot {
    return {
        organizations,
        active_organization_id: organizations[0]?.organization_id ?? null,
        imported_organization_ids: [],
        moved_organization_id: null,
        view: "organization",
        save_error: null,
        is_full_screen: false,
        settings: {
            settings: {
                show_notifications: true,
                mute_sounds: false,
                do_not_disturb: false,
                show_unread_badge: true,
                flash_taskbar: true,
                show_tray_icon: true,
                show_sidebar: true,
                hide_menu_bar: false,
                start_at_login: false,
                start_minimized: false,
                quit_on_close: false,
                update_automatically: true,
                install_beta_updates: false,
                custom_css_file: null,
                check_spelling: true,
                spelling_languages: null,
                ask_where_to_save: false,
                downloads_folder: null,
                theme: "automatic",
                proxy_mode: "system",
                proxy_pac_url: null,
                proxy_rules: null,
                proxy_bypass: "",
                language: null,
            },
            locked: [],
        },
        proxy_problem: null,
        needs_restart: false,
        app_version: "6.0.0",
        updated_by_package_manager: false,
        update: {kind: "idle"},
    };
}
