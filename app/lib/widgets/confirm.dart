import 'package:flutter/material.dart';

import '../theme.dart';

/// Asks her before something is done: what it does, a line each, then
/// *Cancel* or [action]. With [code], a node's whole code under that, to
/// copy.
Future<bool> confirm(
  BuildContext context, {
  required String title,
  required List<String> says,
  required String action,
  String? code,
}) async {
  final yes = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      // With large text it doesn't all fit.
      scrollable: true,
      title: Text(title),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final (i, line) in says.indexed)
            Padding(
              padding: EdgeInsets.only(top: i == 0 ? 0 : Space.m),
              child: Text(line),
            ),
          if (code != null) SelectableText(code),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => Navigator.pop(context, true),
          child: Text(action),
        ),
      ],
    ),
  );
  return yes ?? false;
}
