!macro NSIS_HOOK_POSTINSTALL
  CreateShortCut "$SENDTO\Leven Connect.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--send-to"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$SENDTO\Leven Connect.lnk"
!macroend
