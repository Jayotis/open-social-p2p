import 'package:flutter/material.dart';

import '../community_words.dart';
import '../theme.dart';

/// Asks her whether her profile goes to [community]'s nodes with what she
/// writes there, and says first what it holds. Neither answer is chosen for
/// her, and going back is none: null.
Future<bool?> askShowProfile(
  BuildContext context, {
  required String community,
  required String identity,
}) => showDialog<bool>(
  context: context,
  builder: (context) => AlertDialog(
    scrollable: true,
    title: Text('Show who you are in $community?'),
    content: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, line) in showProfileWords(
          community,
          identity,
        ).indexed) ...[if (i > 0) const SizedBox(height: Space.m), Text(line)],
      ],
    ),
    actionsOverflowButtonSpacing: Space.xs,
    actions: [
      OutlinedButton(
        onPressed: () => Navigator.pop(context, true),
        child: const Text('Show my profile'),
      ),
      OutlinedButton(
        onPressed: () => Navigator.pop(context, false),
        child: Text('Stay as ${shortId(identity)}'),
      ),
    ],
  ),
);
