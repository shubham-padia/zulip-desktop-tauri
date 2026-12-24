; Tauri's setup program saves its folder here, even after the app is removed. Tauri's
; .msi then installs into this folder, which other users of the computer can't open.
; Nothing else reads it.
!macro NSIS_HOOK_POSTINSTALL
    DeleteRegValue SHCTX "${MANUPRODUCTKEY}" ""
!macroend
