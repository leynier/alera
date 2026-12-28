import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workspace_panel.dart';
import 'package:alera/src/features/workbench/presentation/workspace_panel_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// A menu of a pane, the choice under test, and what the choice asks for.
typedef _PaneMenu = ({
  String name,
  Finder Function() button,
  int mouseButton,
  String choice,
  List<String> runs,
});

final List<_PaneMenu> _menus = <_PaneMenu>[
  (
    name: 'the menu of a tool tab',
    button: () => find.text('Search'),
    mouseButton: kSecondaryMouseButton,
    choice: 'Close Others',
    runs: <String>['close tab:notes'],
  ),
  (
    name: 'the pane menu',
    button: () => find.byTooltip('Pane Actions').first,
    mouseButton: kPrimaryButton,
    choice: 'Close Split',
    runs: <String>['merge'],
  ),
  (
    name: 'the add tab menu',
    button: () => find.byTooltip('Add Tab').first,
    mouseButton: kPrimaryButton,
    choice: 'Terminal',
    runs: <String>['terminal'],
  ),
];

WorkspacePanel _panel(String workspaceId) => WorkspacePanel(
  tabKeys: const <String>['tool:search', 'tab:notes', 'tool:explorer'],
  activeKey: 'tool:search',
  paneLayout: WorkbenchLayout(
    workspaceId: workspaceId,
    activeGroupId: 'left',
    root: WorkbenchLayoutNode.split(
      axis: .horizontal,
      ratio: 0.5,
      first: WorkbenchLayoutNode.leaf('left'),
      second: WorkbenchLayoutNode.leaf('right'),
    ),
    groups: <String, WorkbenchPaneGroup>{
      'left': WorkbenchPaneGroup(
        id: 'left',
        tabIds: <String>['tool:search', 'tab:notes'],
        activeTabId: 'tool:search',
      ),
      'right': WorkbenchPaneGroup(
        id: 'right',
        tabIds: <String>['tool:explorer'],
        activeTabId: 'tool:explorer',
      ),
    },
  ),
);

void main() {
  for (final menu in _menus) {
    group(menu.name, () {
      final ran = <String>[];
      setUp(ran.clear);

      Future<void> show(WidgetTester tester, String? workspaceId) async {
        void run(String what) => ran.add('$workspaceId: $what');
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: workspaceId == null
                  ? const SizedBox.shrink()
                  : WorkspacePanelView(
                      workspaceId: workspaceId,
                      panel: _panel(workspaceId),
                      tabs: const [],
                      onSelect: (_) {},
                      onClose: (key) => run('close $key'),
                      onNewTerminal: () => run('terminal'),
                      onHide: () {},
                      onSplitGroup: (_, _) => run('split'),
                      onMergeGroup: (_) => run('merge'),
                      content: const SizedBox.shrink(),
                    ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      final choice = find.widgetWithText(InkWell, menu.choice);

      Future<void> open(WidgetTester tester) async {
        final before = choice.evaluate().length;
        await tester.tap(menu.button(), buttons: menu.mouseButton);
        await tester.pumpAndSettle();
        expect(choice.evaluate().length, before + 1);
      }

      Future<void> expectClosedWithoutChanges(
        WidgetTester tester, {
        required int entriesOnThePage,
      }) async {
        final isOpen = choice.evaluate().length > entriesOnThePage;
        if (isOpen) {
          await tester.tap(choice.last);
          await tester.pumpAndSettle();
        }
        expect(ran, isEmpty);
        expect(isOpen, isFalse, reason: 'the menu must close by itself');
      }

      testWidgets('runs nothing after the workspace changes', (tester) async {
        await show(tester, 'first');
        final onThePage = choice.evaluate().length;
        await open(tester);
        await show(tester, 'second');

        await expectClosedWithoutChanges(tester, entriesOnThePage: onThePage);
      });

      testWidgets('closes when the workspace is removed', (tester) async {
        await show(tester, 'first');
        await open(tester);
        await show(tester, null);

        await expectClosedWithoutChanges(tester, entriesOnThePage: 0);
      });

      testWidgets('still works after a rebuild of the same workspace', (
        tester,
      ) async {
        await show(tester, 'first');
        await open(tester);
        await show(tester, 'first');
        await tester.tap(choice.last);
        await tester.pumpAndSettle();

        expect(ran, <String>[for (final run in menu.runs) 'first: $run']);
      });
    });
  }
}
