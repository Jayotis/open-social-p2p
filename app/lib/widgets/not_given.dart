import 'package:flutter/material.dart';

import '../community_words.dart';
import '../node.dart';
import '../theme.dart';
import 'empty_state.dart';

/// In place of what her node hasn't given yet: that it's being asked, or why
/// there's nothing. While it can't be reached that's said at once, and not
/// after the time a question takes to fail.
class NotGiven extends StatelessWidget {
  const NotGiven({
    super.key,
    required this.node,
    required this.error,
    required this.onAgain,
    this.looking = false,
  });

  final HomeNode node;

  /// Why the last question failed, if one did.
  final String? error;
  final VoidCallback onAgain;

  /// The phone may have kept it from before, and is being asked.
  final bool looking;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: node,
    builder: (context, _) {
      final away = node.reachability == Reachability.offline;
      if (error == null && (!away || looking)) {
        return const Padding(
          padding: EdgeInsets.all(Space.l),
          child: Center(child: CircularProgressIndicator()),
        );
      }
      return EmptyState(
        icon: Icons.cloud_off,
        message: away ? notKeptWords : "Couldn't ask your node: $error",
        action: FilledButton(
          onPressed: onAgain,
          child: const Text('Try again'),
        ),
      );
    },
  );
}

/// Over something from her node that may be old: when it was read, if it's
/// what the phone [kept] of an earlier look, or if the node can't be reached
/// now and [seen] is when it last gave it.
class ReadBefore extends StatelessWidget {
  const ReadBefore({
    super.key,
    required this.node,
    required this.kept,
    required this.seen,
    this.padding = EdgeInsets.zero,
  });

  final HomeNode node;
  final DateTime? kept;
  final DateTime? seen;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: node,
    builder: (context, _) {
      final away = node.reachability == Reachability.offline;
      final read = kept ?? (away ? seen : null);
      if (read == null) return const SizedBox.shrink();
      return Padding(
        padding: padding,
        child: Text(readBeforeWords(read, away: away)),
      );
    },
  );
}
