import 'package:flutter/material.dart';

import '../theme.dart';

/// Reactions people reach for most, one tap away: as many as fit in a row
/// on a small phone.
const quickEmoji = ['👍', '❤️', '😂', '🎉', '😮', '😢'];

/// Lets her choose the emoji to react with: one of a few, or any other from
/// the phone's keyboard. Null if she went back. [oneEmoji] is the check that
/// nodes make.
Future<String?> chooseEmoji(
  BuildContext context, {
  required bool Function(String) oneEmoji,
}) => showModalBottomSheet<String>(
  context: context,
  isScrollControlled: true,
  showDragHandle: true,
  builder: (context) => _EmojiSheet(oneEmoji: oneEmoji),
);

class _EmojiSheet extends StatefulWidget {
  const _EmojiSheet({required this.oneEmoji});

  final bool Function(String) oneEmoji;

  @override
  State<_EmojiSheet> createState() => _EmojiSheetState();
}

class _EmojiSheetState extends State<_EmojiSheet> {
  final _other = TextEditingController();
  bool _not = false;

  @override
  void dispose() {
    _other.dispose();
    super.dispose();
  }

  void _typed(String text) {
    final one = text.trim();
    if (one.isNotEmpty && widget.oneEmoji(one)) {
      Navigator.pop(context, one);
    } else {
      setState(() => _not = one.isNotEmpty);
    }
  }

  @override
  Widget build(BuildContext context) => SafeArea(
    child: Padding(
      padding: EdgeInsets.fromLTRB(
        Space.m,
        0,
        Space.m,
        Space.m + MediaQuery.viewInsetsOf(context).bottom,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceEvenly,
            children: [
              for (final emoji in quickEmoji)
                IconButton(
                  tooltip: 'React with $emoji',
                  onPressed: () => Navigator.pop(context, emoji),
                  icon: Text(emoji, style: const TextStyle(fontSize: 26)),
                ),
            ],
          ),
          const SizedBox(height: Space.s),
          TextField(
            controller: _other,
            onChanged: _typed,
            autocorrect: false,
            enableSuggestions: false,
            decoration: InputDecoration(
              hintText: 'Any other, from your keyboard',
              errorText: _not ? 'One emoji, and nothing else' : null,
            ),
          ),
        ],
      ),
    ),
  );
}
