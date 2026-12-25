; Offer Sift as a mail app in Settings > Apps > Default apps.
;
; Windows lets the user choose who opens mailto: links. An installer that
; writes Software\Classes\mailto would take that choice away and break the
; previous handler on uninstall, so Sift only registers what it can do.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\Sift.Url.mailto" "" "Sift mail link"
  WriteRegStr SHCTX "Software\Classes\Sift.Url.mailto" "URL Protocol" ""
  WriteRegStr SHCTX "Software\Classes\Sift.Url.mailto\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr SHCTX "Software\Classes\Sift.Url.mailto\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr SHCTX "Software\Clients\Mail\Sift" "" "Sift"
  WriteRegStr SHCTX "Software\Clients\Mail\Sift\Capabilities" "ApplicationName" "Sift"
  WriteRegStr SHCTX "Software\Clients\Mail\Sift\Capabilities" "ApplicationDescription" "Fast, quiet email for Gmail"
  WriteRegStr SHCTX "Software\Clients\Mail\Sift\Capabilities\URLAssociations" "mailto" "Sift.Url.mailto"
  WriteRegStr SHCTX "Software\RegisteredApplications" "Sift" "Software\Clients\Mail\Sift\Capabilities"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue SHCTX "Software\RegisteredApplications" "Sift"
  DeleteRegKey SHCTX "Software\Clients\Mail\Sift"
  DeleteRegKey SHCTX "Software\Classes\Sift.Url.mailto"
!macroend
