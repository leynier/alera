import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

part 'workspace_git_diff_panel_lazy_rows_support.dart';
part 'workspace_git_diff_panel_row_focus_test_cases.dart';

/// More rows than any window shows, plus the margin a lazy list builds ahead.
const _oneScreen = 60;

void main() {
  _registerRowFocusTests();
  for (final viewMode in GitDiffViewMode.values) {
    testWidgets('a key in the message builds no ${viewMode.name} row', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: <GitChangeEntry>[
          ..._files(200),
          _file('staged.dart', area: .staged),
        ],
      );
      expect(find.text('Commit'), findsNothing);

      final built = await _countBuiltRows(() async {
        await tester.enterText(_message, 'fix: a');
        await tester.pump();
        await tester.enterText(_message, 'fix: ab');
        await tester.pump();
      });

      expect(built, 0);
      expect(find.text('Commit'), findsOneWidget);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
      expect(panel.calls('commit').single['message'], 'fix: ab');
    });

    testWidgets('only the ${viewMode.name} rows near the screen are built', (
      tester,
    ) async {
      late _Panel panel;
      final opened = await _countBuiltRows(() async {
        panel = await _pump(tester, viewMode: viewMode, entries: _files(5000));
      });
      expect(_mountedRows, inInclusiveRange(5, _oneScreen));
      expect(opened, lessThan(_oneScreen * 4));

      // A scrollbar drag must not build the thousands of rows it skips.
      final jumped = await _countBuiltRows(() async {
        panel.position.jumpTo(panel.position.maxScrollExtent);
        await tester.pump();
      });
      expect(jumped, lessThan(_oneScreen));
      expect(_row('file_4999.dart', viewMode).hitTestable(), findsOneWidget);

      final refreshed = await _countBuiltRows(
        () => panel.refresh(tester, _files(5000, added: 9)),
      );
      expect(refreshed, lessThan(_oneScreen * 3));
      expect(find.text('+9'), findsWidgets);
    });

    testWidgets('${viewMode.name} actions follow the file across a refresh', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _mixed(_files(80)),
      );
      panel.position.jumpTo(900);
      await tester.pumpAndSettle();

      final changes = <List<GitChangeEntry>>[
        // Added above, removed above, then the backend order reversed.
        <GitChangeEntry>[
          _file('aaa/new.dart'),
          _file('aaa/new.dart', area: .staged),
          ..._mixed(_files(80)),
        ],
        _mixed(_files(80).skip(7).toList()),
        _mixed(_files(80)).reversed.toList(),
      ];
      for (final entries in changes) {
        final offset = panel.position.pixels;
        await panel.refresh(tester, entries);
        expect(panel.position.pixels, offset);
        await _expectActionsHitTheirFile(tester, panel, viewMode);
        panel.position.jumpTo(offset + 300);
        await tester.pumpAndSettle();
        await _expectActionsHitTheirFile(tester, panel, viewMode);
        panel.position.jumpTo(offset);
        await tester.pumpAndSettle();
      }

      // Collapsing the first section moves every row below it.
      panel.position.jumpTo(0);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Staged'));
      await tester.pumpAndSettle();
      await _expectActionsHitTheirFile(tester, panel, viewMode);
    });

    testWidgets('a held ${viewMode.name} discard keeps its file', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _files(40),
      );
      final gesture = await tester.startGesture(
        tester.getCenter(_action('file_0003.dart', 'Discard', viewMode)),
        kind: .mouse,
      );
      // Held shorter than a long press, which opens the row menu instead.
      panel.reportChange(<GitChangeEntry>[
        _file('src/dir_0/file_0000a.dart'),
        ..._files(40),
      ]);
      await tester.pump(const Duration(milliseconds: 260));
      await tester.pump();
      expect(_row('file_0000a.dart', viewMode), findsOneWidget);
      await gesture.up();
      await tester.pumpAndSettle();

      await _confirmDiscard(tester);
      expect(
        panel.calls('discard').single['filePath'],
        'src/dir_0/file_0003.dart',
      );
    });

    testWidgets('an open ${viewMode.name} row menu acts on its own file', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _files(100),
      );
      await tester.tapAt(
        tester.getCenter(_row('file_0002.dart', viewMode)),
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      // Enough new files above to push the row out of the built range.
      await panel.refresh(tester, <GitChangeEntry>[
        for (var i = 0; i < 100; i++) _file('aaa/new_$i.dart'),
        ..._files(100),
      ]);
      expect(_row('file_0002.dart', viewMode), findsNothing);

      await tester.tap(find.text('Discard'));
      await tester.pumpAndSettle();
      await _confirmDiscard(tester);
      expect(
        panel.calls('discard').single['filePath'],
        'src/dir_0/file_0002.dart',
      );
    });

    testWidgets('the keyboard reaches ${viewMode.name} rows not built yet', (
      tester,
    ) async {
      final panel = await _pump(
        tester,
        viewMode: viewMode,
        entries: _files(200),
      );
      expect(_row('file_0060.dart', viewMode), findsNothing);
      Focus.of(
        tester.element(
          find.descendant(
            of: _action('file_0000.dart', 'Discard', viewMode),
            matching: find.byType(Icon),
          ),
        ),
      ).requestFocus();
      await tester.pumpAndSettle();
      final files = <String>[];
      // Tab also stops at the Commits header, which overlaps the rows built
      // below the list, so a file takes up to three presses.
      for (var i = 0; i < 180 && files.length < 50; i++) {
        await _tab(tester);
        if (_focusedFile case final file?) {
          _expectFocusOnScreen(tester, panel);
          if (!files.contains(file)) {
            files.add(file);
          }
        }
      }
      expect(files, <String>[
        for (var i = 1; i <= 50; i++)
          'file_${i.toString().padLeft(4, '0')}.dart',
      ]);

      // Scrolled away, the row keeps the focus and Tab goes on from it.
      panel.position.jumpTo(panel.position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(_focusedFile, 'file_0050.dart');
      for (var i = 0; i < 4 && _focusedFile != 'file_0051.dart'; i++) {
        await _tab(tester);
      }
      expect(_focusedFile, 'file_0051.dart');
      _expectFocusOnScreen(tester, panel);

      // So do the arrow keys.
      panel.position.jumpTo(0);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
      expect(_focusedFile, 'file_0052.dart');
      _expectFocusOnScreen(tester, panel);
    });
  }

  testWidgets('a refresh keeps the message, selection, undo and focus', (
    tester,
  ) async {
    final panel = await _pump(tester, entries: _files(300));
    await tester.enterText(_message, 'first');
    await tester.pump(const Duration(seconds: 1));
    await tester.enterText(_message, 'first second');
    await tester.pump(const Duration(seconds: 1));
    final field = tester.state<EditableTextState>(
      find.descendant(of: _message, matching: find.byType(EditableText)),
    );
    const selection = TextSelection(baseOffset: 2, extentOffset: 7);
    field.widget.controller.selection = selection;

    await panel.refresh(tester, _files(290, added: 4));

    expect(field.mounted, isTrue);
    expect(field.widget.controller.text, 'first second');
    expect(field.widget.controller.selection, selection);
    expect(field.widget.focusNode.hasPrimaryFocus, isTrue);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(field.widget.controller.text, 'first');
  });

  testWidgets('rows with and without actions keep their natural height', (
    tester,
  ) async {
    await _pump(
      tester,
      entries: <GitChangeEntry>[
        _file('a.dart'),
        _file('b_module', submodule: _dirtyInside),
        _file('c.dart'),
      ],
    );
    double top(String text) => tester.getCenter(find.text(text)).dy;

    final actionRow =
        tester.getSize(find.byTooltip('Discard').last).height +
        AleraTokens.space4 * 2;
    final plainRow =
        tester.getSize(find.text('b_module')).height + AleraTokens.space4 * 2;
    expect(plainRow, lessThan(actionRow));
    expect(
      top('b_module') - top('a.dart'),
      closeTo((actionRow + plainRow) / 2, 0.5),
    );
    expect(
      top('c.dart') - top('b_module'),
      closeTo((actionRow + plainRow) / 2, 0.5),
    );
  });

  testWidgets('a submodule with thousands of changes is built lazily', (
    tester,
  ) async {
    await _pump(
      tester,
      submodule: _files(3000),
      entries: <GitChangeEntry>[
        _file('a.dart'),
        _file('b_module', submodule: _dirtyInside),
        _file('c.dart'),
      ],
    );
    await tester.tap(find.text('b_module'));
    await tester.pumpAndSettle();
    expect(find.text('b_module/src/dir_0/file_0000.dart'), findsOneWidget);
    expect(_mountedRows, lessThan(_oneScreen));
  });
}
