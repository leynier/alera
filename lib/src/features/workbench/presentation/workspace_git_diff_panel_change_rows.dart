part of 'workspace_git_diff_panel.dart';

/// One line of the changes list. [key] names the file or folder, never its
/// position, so a pressed, hovered or focused row follows its file when a
/// refresh moves it.
sealed class const _GitChangeRow({required final String key}) {
  /// Rows with an action button share one height; the others are as tall as
  /// their text.
  bool get hasActions;
}

class const _GitFileChangeRow({
  required super.key,
  required final GitChangeEntry entry,
  required final int depth,
}) extends _GitChangeRow {
  @override
  bool get hasActions =>
      entry.canStageFromParent ||
      entry.canUnstageFromParent ||
      entry.canDiscardFromParent;
}

class const _GitDirectoryChangeRow({
  required super.key,
  required final GitChangeTreeRow row,
  required final _GitDirectoryCapabilities capabilities,
}) extends _GitChangeRow {
  @override
  bool get hasActions =>
      capabilities.canStage ||
      capabilities.canUnstage ||
      capabilities.canDiscard;
}

class _GitDirectoryCapabilities {
  bool canStage = false;
  bool canUnstage = false;
  bool canDiscard = false;

  void include(GitChangeEntry entry) {
    canStage = canStage || entry.canStageFromParent;
    canUnstage = canUnstage || entry.canUnstageFromParent;
    canDiscard = canDiscard || entry.canDiscardFromParent;
  }
}

/// Consecutive rows of the same height class, ended early by a submodule whose
/// own changes are shown right below it.
class const _GitChangeRowRun({
  required final List<_GitChangeRow> rows,
  final _GitFileChangeRow? expandedSubmodule,
});

List<_GitChangeRow> _flatChangeRows(GitChangeGroup group) {
  return <_GitChangeRow>[
    for (final entry in group.entries)
      _GitFileChangeRow(key: entry.id, entry: entry, depth: 0),
  ];
}

/// The rows of the tree that no collapsed folder hides.
List<_GitChangeRow> _treeChangeRows(
  GitChangeGroup group,
  Set<String> collapsedTreeNodes,
) {
  final capabilities = _directoryCapabilities(group.treeRows);
  final rows = <_GitChangeRow>[];
  int? collapsedDepth;
  for (final row in group.treeRows) {
    final hiddenDepth = collapsedDepth;
    if (hiddenDepth != null) {
      if (row.depth > hiddenDepth) {
        continue;
      }
      collapsedDepth = null;
    }
    if (row.entry case final entry?) {
      rows.add(
        _GitFileChangeRow(key: entry.id, entry: entry, depth: row.depth),
      );
      continue;
    }
    final nodeKey = _treeNodeKey(group, row.path);
    rows.add(
      _GitDirectoryChangeRow(
        key: nodeKey,
        row: row,
        capabilities: capabilities[row.path] ?? _GitDirectoryCapabilities(),
      ),
    );
    if (collapsedTreeNodes.contains(nodeKey)) {
      collapsedDepth = row.depth;
    }
  }
  return rows;
}

Map<String, _GitDirectoryCapabilities> _directoryCapabilities(
  List<GitChangeTreeRow> rows,
) {
  final result = <String, _GitDirectoryCapabilities>{};
  for (final row in rows) {
    final entry = row.entry;
    if (entry == null) {
      continue;
    }
    final parts = entry.path
        .split('/')
        .where((part) => part.isNotEmpty)
        .toList(growable: false);
    var directoryPath = '';
    for (var index = 0; index < parts.length - 1; index += 1) {
      directoryPath = directoryPath.isEmpty
          ? parts[index]
          : '$directoryPath/${parts[index]}';
      result
          .putIfAbsent(directoryPath, _GitDirectoryCapabilities.new)
          .include(entry);
    }
  }
  return result;
}

List<_GitChangeRowRun> _changeRowRuns(
  List<_GitChangeRow> rows, {
  required Set<String> expandedSubmodules,
}) {
  final runs = <_GitChangeRowRun>[];
  var pending = <_GitChangeRow>[];
  for (final row in rows) {
    if (pending.isNotEmpty && pending.last.hasActions != row.hasActions) {
      runs.add(_GitChangeRowRun(rows: pending));
      pending = <_GitChangeRow>[];
    }
    pending.add(row);
    if (row is _GitFileChangeRow &&
        row.entry.isExpandableSubmodule &&
        expandedSubmodules.contains(row.entry.id)) {
      runs.add(_GitChangeRowRun(rows: pending, expandedSubmodule: row));
      pending = <_GitChangeRow>[];
    }
  }
  if (pending.isNotEmpty) {
    runs.add(_GitChangeRowRun(rows: pending));
  }
  return runs;
}

/// Builds only the rows of [run] near the viewport.
class const _GitChangeRowSliver({
  super.key,
  required final _GitChangeRowRun run,
  required final Widget Function(_GitChangeRow row) itemBuilder,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = run.rows;
    final delegate = _lazyRowDelegate(
      keys: <String>[for (final row in rows) row.key],
      itemBuilder: (index) => itemBuilder(rows[index]),
    );
    if (!rows.first.hasActions) {
      return SliverList(delegate: delegate);
    }
    // A known height lets a scrollbar drag jump across thousands of rows
    // without building the ones it skips.
    return SliverPrototypeExtentList(
      delegate: delegate,
      prototypeItem: const _GitActionRowPrototype(),
    );
  }
}

SliverChildBuilderDelegate _lazyRowDelegate({
  required List<String> keys,
  required Widget Function(int index) itemBuilder,
}) {
  late final indexes = <String, int>{
    for (final (index, key) in keys.indexed) key: index,
  };
  return SliverChildBuilderDelegate(
    (context, index) => _FocusedRowKeepAlive(
      key: ValueKey<String>(keys[index]),
      child: itemBuilder(index),
    ),
    childCount: keys.length,
    findChildIndexCallback: (key) =>
        key is ValueKey<String> ? indexes[key.value] : null,
    addSemanticIndexes: false,
  );
}

/// Has the height of every row with an action button. It is measured, never
/// painted, and its disabled button cannot take the focus.
class const _GitActionRowPrototype() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      depth: 0,
      onTap: () {},
      child: Row(
        children: <Widget>[
          Text('', style: Theme.of(context).textTheme.bodySmall),
          const AleraIconButton(icon: AleraIcons.gitStage, onPressed: null),
        ],
      ),
    );
  }
}
