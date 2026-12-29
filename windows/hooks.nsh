; Installer hooks for MD Viewer Lite.
; Windows 10 and 11 do not allow an installer to become the default app
; by writing the registry. These keys only register the app so it appears
; in Open with and in Settings > Default apps. The user confirms the default.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\MD Viewer Lite\Capabilities" "ApplicationName" "MD Viewer Lite"
  WriteRegStr HKCU "Software\MD Viewer Lite\Capabilities" "ApplicationDescription" "Offline Markdown viewer"
  WriteRegStr HKCU "Software\MD Viewer Lite\Capabilities\FileAssociations" ".md" "MDViewerLite.Markdown"
  WriteRegStr HKCU "Software\MD Viewer Lite\Capabilities\FileAssociations" ".markdown" "MDViewerLite.Markdown"
  WriteRegStr HKCU "Software\RegisteredApplications" "MD Viewer Lite" "Software\MD Viewer Lite\Capabilities"

  ; Also list the app under Open with, without relying on the class default alone.
  WriteRegStr HKCU "Software\Classes\.md\OpenWithProgids" "MDViewerLite.Markdown" ""
  WriteRegStr HKCU "Software\Classes\.markdown\OpenWithProgids" "MDViewerLite.Markdown" ""

  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'

  ${If} $PassiveMode != 1
  ${AndIfNot} ${Silent}
    MessageBox MB_YESNO|MB_ICONQUESTION "MD Viewer Lite is installed.$\r$\n$\r$\nWindows asks you to confirm the default app for .md and .markdown files.$\r$\nOpen Default apps settings now?" IDNO mdv_skip_defaults
      ExecShell "open" "ms-settings:defaultapps"
    mdv_skip_defaults:
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\RegisteredApplications" "MD Viewer Lite"
  DeleteRegKey HKCU "Software\MD Viewer Lite\Capabilities"
  DeleteRegKey /ifempty HKCU "Software\MD Viewer Lite"
  DeleteRegValue HKCU "Software\Classes\.md\OpenWithProgids" "MDViewerLite.Markdown"
  DeleteRegValue HKCU "Software\Classes\.markdown\OpenWithProgids" "MDViewerLite.Markdown"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
