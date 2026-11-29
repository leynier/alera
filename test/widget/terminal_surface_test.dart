import 'dart:async';
import 'dart:convert';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_text_actions_scope.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/shared/infra/uri/external_uri_launcher.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/domain/terminal_theme_catalog.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/terminal_composer_attachment.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/terminal_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_terminal_refresh.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:ghostty_vte_flutter/ghostty_vte_flutter.dart';
import 'package:xterm2/xterm.dart' as xterm;

part 'terminal_surface_core_test_cases.dart';
part 'terminal_surface_clipboard_test_cases.dart';
part 'terminal_surface_composer_test_cases.dart';
part 'terminal_surface_composer_submit_test_cases.dart';
part 'terminal_surface_interaction_test_cases.dart';
part 'terminal_surface_tab_switch_test_cases.dart';
part 'terminal_surface_retention_test_cases.dart';
part 'terminal_surface_workspace_refresh_test_cases.dart';
part 'terminal_surface_toolbar_test_cases.dart';
part 'terminal_surface_test_harness.dart';

void main() {
  _registerTerminalSurfaceRuntimeTests();
  _registerTerminalSurfaceClipboardTests();
  _registerTerminalSurfaceComposerTests();
  _registerTerminalSurfaceComposerSubmitTests();
  _registerTerminalSurfaceInteractionTests();
  _registerTerminalSurfaceTabSwitchTests();
  _registerTerminalSurfaceRetentionTests();
  _registerTerminalSurfaceWorkspaceRefreshTests();
  _registerTerminalSurfaceToolbarTests();
}
