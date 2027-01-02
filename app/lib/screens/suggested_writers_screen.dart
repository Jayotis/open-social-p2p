import 'dart:async';

import 'package:flutter/material.dart';

import '../communities.dart';
import '../community_membership.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/community_check.dart';
import '../widgets/confirm.dart';
import '../widgets/person_avatar.dart';
import '../widgets/sky_bar.dart';

/// For a moderator: whom she might recognize as Writers (ADR 0048 §5.4).
/// The list is her own node's, and goes to nobody. It's for a person to
/// look at: being on it makes nobody a Writer, and it doesn't say how many
/// suggested whom.
class SuggestedWritersScreen extends StatefulWidget {
  const SuggestedWritersScreen({
    super.key,
    required this.communities,
    required this.id,
  });

  final Communities communities;

  /// The community's ID.
  final String id;

  @override
  State<SuggestedWritersScreen> createState() => _SuggestedWritersScreenState();
}

class _SuggestedWritersScreenState extends State<SuggestedWritersScreen> {
  /// Null until the node answered once.
  List<WriterSuggestion>? _list;

  /// Why the node didn't give it, when it was last asked.
  String? _error;

  /// She recognized someone and the node hasn't answered yet.
  bool _waiting = false;

  /// The read of her communities the list was last asked for after.
  int _after = 0;
  int _asked = 0;

  @override
  void initState() {
    super.initState();
    _after = widget.communities.lastRead;
    widget.communities.addListener(_follow);
  }

  @override
  void dispose() {
    widget.communities.removeListener(_follow);
    super.dispose();
  }

  /// Asks whenever her communities were read: [KeepCurrent] does that when
  /// the screen opens and while she looks, and a change does after it.
  void _follow() {
    final read = widget.communities.lastRead;
    if (read == _after) return;
    _after = read;
    unawaited(_ask());
  }

  Future<void> _ask() async {
    final ask = ++_asked;
    List<WriterSuggestion>? list;
    String? error;
    try {
      list = await widget.communities.writerSuggestions(widget.id);
    } catch (e) {
      error = describeError(e);
    }
    // One asked later answers for this one too.
    if (!mounted || ask != _asked) return;
    setState(() {
      _list = list ?? _list;
      _error = error;
    });
  }

  Future<void> _recognize(WriterSuggestion s) async {
    if (!await confirm(
      context,
      title: recognizeTitle(s),
      says: recognizeWords,
      action: 'Recognize',
    )) {
      return;
    }
    if (!mounted) return;
    setState(() => _waiting = true);
    try {
      await widget.communities.recognizeWriter(widget.id, s);
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Not recognized: ${describeError(e)}')),
        );
      }
    } finally {
      if (mounted) setState(() => _waiting = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    return Scaffold(
      appBar: SkyBar(AppBar(title: const Text('Suggested Writers'))),
      body: KeepCurrent(
        communities: c,
        child: ListenableBuilder(
          listenable: c,
          builder: (context, _) => _body(context, c),
        ),
      ),
    );
  }

  Widget _body(BuildContext context, Communities c) {
    final theme = Theme.of(context);
    final name = c.find(widget.id)?.name;
    final list = _list;
    // Marked as old already, it needs no second word for the same.
    final error = c.old ? null : _error;
    Widget line(String text, {TextStyle? style}) => Padding(
      padding: const EdgeInsets.all(Space.m),
      child: Text(text, style: style),
    );
    return ListView(
      padding: const EdgeInsets.symmetric(vertical: Space.s),
      children: [
        if (c.old) LastRead(c),
        if (name != null) line(name, style: theme.textTheme.titleMedium),
        line(suggestedWords),
        if (error != null)
          line(
            "Couldn't read the list: $error",
            style: TextStyle(color: theme.colorScheme.error),
          )
        else if (list == null && !c.old)
          line('Asking your node…')
        else if (list != null && list.isEmpty)
          line(nobodySuggestedWords)
        else
          for (final s in list ?? const <WriterSuggestion>[]) _tile(c, s),
      ],
    );
  }

  Widget _tile(Communities c, WriterSuggestion s) => ListTile(
    leading: InitialAvatar(name: s.name ?? '', seed: s.identity),
    title: Text(suggestedName(s)),
    subtitle: Text(suggestionWords(s, now: c.now)),
    trailing: s.offeredUntil == null
        ? OutlinedButton(
            onPressed: c.reachable && !_waiting ? () => _recognize(s) : null,
            child: const Text('Recognize'),
          )
        : null,
  );
}
