/// A new subscription's check on screen (ADR 0047, amended 2026-12-22, part
/// 3): what each node asked did, the time left, and what she can do
/// meanwhile. The subscribe sheet and the community's page both show it.
library;

import 'dart:async';

import 'package:flutter/material.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';

/// Keeps what [child] shows of her communities current while she can see it:
/// it reads them when the screen opens, when she comes back to it, when the
/// phone reaches the node again, and every [every] in between, or
/// [everyChecking] while a new subscription is being checked. One read at a
/// time. Nothing is read under another screen, which reads for itself, or
/// with the app in the background, where it lets go of the node to save the
/// battery. While the app doesn't reach the node it waits until it does.
class KeepCurrent extends StatefulWidget {
  const KeepCurrent({
    super.key,
    required this.communities,
    required this.child,
    this.checking = false,
    this.every = const Duration(seconds: 10),
    this.everyChecking = const Duration(seconds: 3),
  });

  final Communities communities;
  final Widget child;

  /// A check goes on that the phone hasn't read of, as while the request
  /// that begins one waits for its answer.
  final bool checking;

  final Duration every;
  final Duration everyChecking;

  @override
  State<KeepCurrent> createState() => _KeepCurrentState();
}

class _KeepCurrentState extends State<KeepCurrent> with WidgetsBindingObserver {
  Timer? _timer;
  Duration? _period;

  /// No screen or dialog is over it.
  bool _onTop = true;
  bool _inBackground = false;

  /// She came back while another read was under way, which may have begun
  /// before: one more follows it.
  bool _owed = false;
  bool _wasOnline = false;

  bool get _seen => _onTop && !_inBackground;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    widget.communities.addListener(_told);
    _wasOnline = widget.communities.online();
  }

  /// When it opens, and when something came over it or went.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _onTop = ModalRoute.isCurrentOf(context) ?? true;
    _follow(back: true);
  }

  /// The two states the app itself goes by (`HomeNode`).
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) {
      _inBackground = true;
      _follow();
    } else if (state == AppLifecycleState.resumed && _inBackground) {
      _inBackground = false;
      _follow(back: true);
    }
  }

  @override
  void didUpdateWidget(KeepCurrent old) {
    super.didUpdateWidget(old);
    if (old.communities != widget.communities) {
      old.communities.removeListener(_told);
      widget.communities.addListener(_told);
      _wasOnline = widget.communities.online();
    }
    _follow();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.communities.removeListener(_told);
    _timer?.cancel();
    super.dispose();
  }

  /// Something was read, or the app reached the node or lost it.
  void _told() {
    final online = widget.communities.online();
    final again = online && !_wasOnline;
    _wasOnline = online;
    _follow(back: again || _owed);
  }

  /// Starts or stops the reading. When she's [back] at it, what it shows
  /// may be old, so it reads at once.
  void _follow({bool back = false}) {
    if (!_seen) {
      _timer?.cancel();
      _timer = null;
      _owed = false;
      return;
    }
    final c = widget.communities;
    final period = widget.checking || c.checking
        ? widget.everyChecking
        : widget.every;
    if (_timer == null || period != _period) {
      _timer?.cancel();
      _period = period;
      _timer = Timer.periodic(period, (_) {
        if (c.online()) _read();
      });
    }
    if (back) _read(owed: true);
  }

  void _read({bool owed = false}) {
    final c = widget.communities;
    if (c.reading) {
      _owed = _owed || owed;
      return;
    }
    _owed = false;
    unawaited(c.refresh());
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// The line over a state that isn't current.
class LastRead extends StatelessWidget {
  const LastRead(this.communities, {super.key});

  final Communities communities;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: const Icon(Icons.cloud_off),
      title: Text(lastReadWords(communities)),
    );
  }
}

/// What she can do on a screen, kept in reach under what scrolls.
class ActionBar extends StatelessWidget {
  const ActionBar({super.key, required this.actions, this.says});

  final List<Widget> actions;

  /// A line over them.
  final String? says;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: Theme.of(context).colorScheme.surfaceContainer,
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: Space.m,
            vertical: Space.s,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (says != null) Text(says!),
              Wrap(spacing: Space.s, runSpacing: Space.s, children: actions),
            ],
          ),
        ),
      ),
    );
  }
}

/// What each node asked for a community did, in the order they're asked.
class CheckContacts extends StatelessWidget {
  const CheckContacts(this.contacts, {super.key, this.over = false});

  final List<CommunityContact> contacts;

  /// The check has ended.
  final bool over;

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
            subtitle: Text(contactWords(c, over: over)),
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

/// *Add a contact* and *Cancel* for a new subscription's check while it goes
/// on, for the foot of the screen that shows it. Cancel ends the check and never a subscription: if a node sent
/// the community a moment before, she's told that she's subscribed.
class CheckActions extends StatefulWidget {
  const CheckActions({
    super.key,
    required this.communities,
    required this.check,
  });

  final Communities communities;
  final CommunityCheck check;

  @override
  State<CheckActions> createState() => _CheckActionsState();
}

class _CheckActionsState extends State<CheckActions> {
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
    final can = widget.communities.reachable && !_waiting;
    return ActionBar(
      says: _waiting ? 'Waiting for your node…' : null,
      actions: [
        if (widget.check.contacts.length < maxContacts)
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
    );
  }
}

/// How a new subscription's check goes: what each node asked did so far, and
/// the time left. [CheckActions] goes with it.
class OpenCheck extends StatelessWidget {
  const OpenCheck({super.key, required this.communities, required this.check});

  final Communities communities;
  final CommunityCheck check;

  @override
  Widget build(BuildContext context) {
    final c = communities;
    final contacts = check.contacts;
    final left = leftWords(c.timeLeft(check.id));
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
        if (!c.reachable)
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
      ],
    );
  }
}

/// What each node asked did, in the check that subscribed her: which one
/// sent her the community first.
class ServedCheck extends StatelessWidget {
  const ServedCheck(this.check, {super.key});

  final CommunityCheck check;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          servedWords(check),
          style: Theme.of(context).textTheme.titleMedium,
        ),
        CheckContacts(check.contacts, over: true),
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
        CheckContacts(check.contacts, over: true),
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
  // A link says which community it leads into.
  if (read.id != id) {
    return (null, 'That leads into another community.');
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
      // With large text and the keyboard up it doesn't all fit.
      scrollable: true,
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
