import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../community_words.dart';
import '../theme.dart';

/// The longest reply, in bytes, as every node counts it (ADR 0049, 6.2).
const maxCommunityReplyBytes = 4000;

/// Where she writes in a community's thread (Doc 46, R3). It says before she
/// types what she may write here, and keeps her words after any refusal.
class ReplyBar extends StatelessWidget {
  const ReplyBar({
    super.key,
    required this.text,
    required this.focus,
    required this.hint,
    required this.textOpen,
    required this.emojiOnly,
    required this.online,
    required this.sending,
    required this.onSend,
    this.blocked,
    this.answering,
    this.onNotAnswering,
    this.refused,
  });

  final TextEditingController text;
  final FocusNode focus;
  final String hint;

  /// Text, or only emoji until a member's node has vouched for hers.
  final bool textOpen;

  /// The check that nodes make of a reply before text is open.
  final bool Function(String) emojiOnly;
  final bool online;
  final bool sending;
  final VoidCallback onSend;

  /// Why nothing can be sent now, though she has words in the field.
  final String? blocked;

  /// Whom she's answering, and with what words. Null for the post, or for
  /// what the page is about.
  final String? answering;
  final VoidCallback? onNotAnswering;

  /// Why the last one wasn't taken.
  final String? refused;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (answering != null)
          Row(
            children: [
              const SizedBox(width: Space.m),
              Expanded(
                child: Text(
                  answering!,
                  style: quiet,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              IconButton(
                tooltip: 'Not to this one',
                visualDensity: VisualDensity.compact,
                onPressed: onNotAnswering,
                icon: const Icon(Icons.close, size: 18),
              ),
            ],
          )
        else
          const SizedBox(height: Space.s),
        if (!textOpen) _line(emojiOnlyWords, quiet),
        if (!online)
          _line(notNowWords, quiet)
        else if (blocked != null)
          _line(blocked!, quiet),
        if (refused != null)
          Semantics(
            liveRegion: true,
            child: _line(
              refused!,
              theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.error,
              ),
            ),
          ),
        Padding(
          padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.s, Space.s),
          child: ValueListenableBuilder(
            valueListenable: text,
            builder: (context, value, _) {
              final bytes = utf8.encode(value.text.trim()).length;
              final tooLong = bytes > maxCommunityReplyBytes;
              return Row(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Expanded(
                    child: TextField(
                      controller: text,
                      focusNode: focus,
                      minLines: 1,
                      maxLines: 5,
                      textCapitalization: TextCapitalization.sentences,
                      inputFormatters: [if (!textOpen) _OnlyEmoji(emojiOnly)],
                      decoration: InputDecoration(
                        hintText: hint,
                        errorText: tooLong
                            ? 'Too long: $bytes of $maxCommunityReplyBytes '
                                  'bytes'
                            : null,
                      ),
                    ),
                  ),
                  IconButton(
                    tooltip: 'Send reply',
                    onPressed:
                        online &&
                            blocked == null &&
                            !sending &&
                            bytes > 0 &&
                            !tooLong
                        ? onSend
                        : null,
                    icon: sending
                        ? const SizedBox.square(
                            dimension: 20,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.send),
                  ),
                ],
              );
            },
          ),
        ),
      ],
    );
  }

  Widget _line(String words, TextStyle? style) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.m, Space.s),
    child: Text(words, style: style),
  );
}

/// Takes emoji only. What she had stays when something else is typed.
class _OnlyEmoji extends TextInputFormatter {
  const _OnlyEmoji(this.emojiOnly);

  final bool Function(String) emojiOnly;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue before,
    TextEditingValue after,
  ) {
    final text = after.text;
    // Less of what was there is always fine: she may take her own words out.
    if (text.trim().isEmpty || text.length < before.text.length) return after;
    return emojiOnly(text) ? after : before;
  }
}
