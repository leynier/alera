// Dependencies such as gpt_markdown, code_forge and flutter_directory_tree
// still build their widgets from this deprecated copy of Material.
// ignore: deprecated_member_use
import 'package:flutter/material.dart' as legacy;
import 'package:material_ui/material_ui.dart';

/// Gives widgets from dependencies that still import
/// `package:flutter/material.dart` the app theme, the Material localizations
/// and a Material ancestor of their own library.
///
/// `material_ui` is a separate copy of Material: a legacy `InkWell`,
/// `Checkbox` or `TextField` does not see a `material_ui` `Material`, and
/// throws "No Material widget found" when it builds or is tapped. The app
/// builder wraps everything in [AleraLegacyMaterialBridge]; widgets that host a
/// legacy subtree wrap it in [LegacyMaterialScope] so its ink paints over
/// their own surface instead of the app root.
class const AleraLegacyMaterialBridge({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    // ignore: deprecated_member_use
    return MaterialUiCompatibilityBridge(
      child: LegacyMaterialScope(child: child),
    );
  }
}

/// A transparent legacy Material for a subtree built by a dependency that
/// still imports `package:flutter/material.dart`. It keeps the surrounding
/// [DefaultTextStyle], so wrapping a subtree does not restyle it.
class const LegacyMaterialScope({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final outer = DefaultTextStyle.of(context);
    return legacy.Material(
      type: legacy.MaterialType.transparency,
      textStyle: outer.style,
      child: DefaultTextStyle(
        style: outer.style,
        textAlign: outer.textAlign,
        softWrap: outer.softWrap,
        overflow: outer.overflow,
        maxLines: outer.maxLines,
        textWidthBasis: outer.textWidthBasis,
        textHeightBehavior: outer.textHeightBehavior,
        child: child,
      ),
    );
  }
}
