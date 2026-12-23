/// A new subscription's check on screen (ADR 0047, amended 2026-12-22, part
/// 3): what each node asked did, the time left, and what she can do
/// meanwhile. The subscribe sheet and the community's page both show it.
library;

import 'dart:async';

import 'package:flutter/material.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';

/// Reads her communities again every few seconds while a new subscription
/// is being checked, for the screen [child]. One read at a time: a node out
/// of reach is asked again once the last try is over. Only while she can
/// see it: nothing is read under another screen, which reads for itself, or
/// with the app in the background, where it lets go of the node to save the
/// battery.
class WhileChecking extends StatefulWidget {
  const WhileChecking({
    super.key,
    required this.communities,
    required this.child,
    this.also = false,
    this.every = const Duration(seconds: 3),
  });

  final Communities communities;
  final Widget child;

  /// Read even when no check is known of, as while the request that begins
  /// one waits for its answer.
  final bool also;

  final Duration every;

  @override
  State<WhileChecking> createState() => _WhileCheckingState();
}

class _WhileCheckingState extends State<WhileChecking>
    with WidgetsBindingObserver {
  Timer? _timer;
  bool _reading = false;

  /// No screen or dialog is over it.
  bool _onTop = true;
  bool _inBackground = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.communities.addListener(_follow);
    _follow();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _onTop = ModalRoute.isCurrentOf(context) ?? true;
    _follow(back: true);
  }

  /// The two states the app itself goes by (`HomeNode`).
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) _inBackground = true;
    if (state == AppLifecycleState.resumed) _inBackground = false;
    _follow(back: true);
  }

  @override
  void didUpdateWidget(WhileChecking old) {
    super.didUpdateWidget(old);
    if (old.communities != widget.communities) {
      old.communities.removeListener(_follow);
      widget.communities.addListener(_follow);
    }
    _follow();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.communities.removeListener(_follow);
    _timer?.cancel();
    super.dispose();
  }

  /// Starts or stops the reading. When she's [back] at it, what it shows
  /// may be old, so it reads at once.
  void _follow({bool back = false}) {
    if (!_onTop ||
        _inBackground ||
        !widget.also && !widget.communities.checking) {
      _timer?.cancel();
      _timer = null;
    } else if (_timer == null) {
      _timer = Timer.periodic(widget.every, (_) => _read());
      if (back) _read();
    }
  }

  Future<void> _read() async {
    if (_reading) return;
    _reading = true;
    try {
      await widget.communities.refresh();
    } finally {
      _reading = false;
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// What each node asked for a community did, in the order they're asked.
class CheckContacts extends StatelessWidget {
  const CheckContacts(this.contacts, {super.key});

  final List<CommunityContact> contacts;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        for (final c in contacts)
          ListTile(
            dense: true,
            contentPadding: EdgeInsets.zero,
            leading: Icon(_icon(c.answer)),
            title: Text(nodeName(c.code)),
            subtitle: Text(contactWords(c)),
          ),
      ],
    );
  }

  static IconData _icon(ContactAnswer answer) => switch (answer) {
    ContactAnswer.notAsked => Icons.schedule,
    ContactAnswer.noAnswer => Icons.cloud_off,
    ContactAnswer.busy => Icons.hourglass_empty,
    ContactAnswer.notServing => Icons.remove_circle_outline,
    ContactAnswer.badRecord => Icons.error_outline,
    ContactAnswer.served => Icons.check_circle_outline,
  };
}

/// A new subscription's check while it goes on, with *Add a contact* and
/// *Cancel*. Cancel ends the check and never a subscription: if a node sent
/// the community a moment before, she's told that she's subscribed.
class OpenCheck extends StatefulWidget {
  const OpenCheck({super.key, required this.communities, required this.check});

  final Communities communities;
  final CommunityCheck check;

  @override
  State<OpenCheck> createState() => _OpenCheckState();
}

class _OpenCheckState extends State<OpenCheck> {
  /// She asked for something and the node hasn't answered yet.
  bool _waiting = false;

  Future<void> _send(Future<String?> Function() send) async {
    // This goes from the screen when the check ends, and what's said stays.
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _waiting = true);
    final says = await send();
    if (mounted) setState(() => _waiting = false);
    if (says != null) {
      messenger.showSnackBar(SnackBar(content: Text(says)));
    }
  }

  Future<void> _cancel() => _send(() async {
    final c = widget.communities;
    final id = widget.check.id;
    try {
      final end = await c.cancelCheck(id);
      return end == CheckEnd.subscribed ? cancelledTooLateWords : null;
    } catch (e) {
      // The answer may have been lost on its way, so the node is asked what
      // it has rather than guessed at.
      if (!await c.refresh()) {
        return "$cantReachNode It may not have heard that you cancelled: "
            'this shows whether it did once your phone reaches it.';
      }
      return c.find(id) == null ? null : 'Not cancelled: ${describeError(e)}';
    }
  });

  Future<void> _add() async {
    final c = widget.communities;
    final check = widget.check;
    final nodes = await askForContact(
      context,
      c,
      check.id,
      says:
          'The code of another node that carries this community. Your node '
          'asks it next.',
      have: [for (final contact in check.contacts) contact.code],
    );
    if (nodes == null || !mounted) return;
    await _send(() async {
      try {
        await c.addContacts(check.id, nodes);
        return null;
      } catch (e) {
        await c.refresh();
        return 'Not added: ${describeError(e)}';
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    final contacts = widget.check.contacts;
    final left = leftWords(c.timeLeft(widget.check.id));
    final can = c.reachable && !_waiting;
    final full = contacts.length >= maxContacts;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Working(checkingWords),
        if (left != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s),
            child: Text('$left.'),
          ),
        if (c.stale)
          const Padding(
            padding: EdgeInsets.only(top: Space.s),
            child: Text(stillCheckingWords),
          ),
        const SizedBox(height: Space.s),
        CheckContacts(contacts),
        if (contacts.isNotEmpty && contacts.every((c) => c.saidNo))
          Text(
            'None of these nodes sent this community, and your node has '
            'nobody else to ask.${full ? '' : ' Add a contact, or cancel.'}',
          )
        else if (contacts.any(
          (c) =>
              c.answer == ContactAnswer.noAnswer ||
              c.answer == ContactAnswer.busy,
        ))
          const Text(
            "Your node asks one that was busy, or didn't answer, again a few "
            'minutes later, up to 4 times.',
          ),
        if (full)
          const Padding(
            padding: EdgeInsets.only(top: Space.s),
            child: Text(
              'One check asks $maxContacts nodes at most. To try others, '
              'cancel it and subscribe again.',
            ),
          ),
        const SizedBox(height: Space.s),
        Wrap(
          spacing: Space.s,
          runSpacing: Space.s,
          children: [
            if (!full)
              OutlinedButton.icon(
                onPressed: can ? _add : null,
                icon: const Icon(Icons.add_link),
                label: const Text('Add a contact'),
              ),
            OutlinedButton(
              onPressed: can ? _cancel : null,
              child: const Text('Cancel'),
            ),
          ],
        ),
        if (_waiting)
          const Padding(
            padding: EdgeInsets.only(top: Space.s),
            child: Text('Waiting for your node…'),
          ),
      ],
    );
  }
}

/// A new subscription's check that ended with her not subscribed: how, and
/// what each node asked did.
class OverCheck extends StatelessWidget {
  const OverCheck(this.check, {super.key});

  final CommunityCheck check;

  @override
  Widget build(BuildContext context) {
    final end = check.ended ?? CheckEnd.unknown;
    final colors = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          endWords(end),
          style: end == CheckEnd.cancelled
              ? null
              : TextStyle(color: colors.error),
        ),
        const SizedBox(height: Space.s),
        CheckContacts(check.contacts),
      ],
    );
  }
}

/// Something under way, in words.
class Working extends StatelessWidget {
  const Working(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        const SizedBox(
          width: 20,
          height: 20,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
        const SizedBox(width: Space.m),
        Expanded(child: Text(text)),
      ],
    );
  }
}

/// Reads [text] as the codes of nodes to reach the community [id] through,
/// added to those she [have]: all of them in order, each once. Null with
/// why, in plain words, when it can't be taken. A whole code of the same
/// community gives the nodes it names.
Future<(List<String>?, String?)> readContacts(
  Communities c,
  String id,
  String text, {
  List<String> have = const [],
}) async {
  final CommunityCode read;
  try {
    read = await c.readCode('$id $text');
  } catch (_) {
    return (null, "That isn't a node's code.");
  }
  if (read.nodes.isEmpty) {
    return (null, 'That code names no node.');
  }
  final all = [
    ...have,
    for (final node in read.nodes)
      if (!have.contains(node)) node,
  ];
  if (all.length > maxContacts) {
    return (null, 'One check asks $maxContacts nodes at most.');
  }
  return (all, null);
}

/// Asks for another node's code. The new ones she gave, or null.
Future<List<String>?> askForContact(
  BuildContext context,
  Communities communities,
  String id, {
  required String says,
  List<String> have = const [],
}) => showDialog<List<String>>(
  context: context,
  builder: (_) =>
      _ContactDialog(communities: communities, id: id, says: says, have: have),
);

class _ContactDialog extends StatefulWidget {
  const _ContactDialog({
    required this.communities,
    required this.id,
    required this.says,
    required this.have,
  });

  final Communities communities;
  final String id;
  final String says;
  final List<String> have;

  @override
  State<_ContactDialog> createState() => _ContactDialogState();
}

class _ContactDialogState extends State<_ContactDialog> {
  final _text = TextEditingController();
  String? _wrong;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final (all, wrong) = await readContacts(
      widget.communities,
      widget.id,
      _text.text.trim(),
      have: widget.have,
    );
    if (!mounted) return;
    if (all == null) {
      setState(() => _wrong = wrong);
      return;
    }
    final added = all.sublist(widget.have.length);
    if (added.isEmpty) {
      setState(() => _wrong = 'Your node has that one already.');
      return;
    }
    Navigator.pop(context, added);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Add a contact'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(widget.says),
          const SizedBox(height: Space.s),
          TextField(
            controller: _text,
            autofocus: true,
            decoration: InputDecoration(
              hintText: "A node's code",
              errorText: _wrong,
            ),
            onChanged: (_) => setState(() => _wrong = null),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: _text.text.trim().isEmpty ? null : _add,
          child: const Text('Add'),
        ),
      ],
    );
  }
}
