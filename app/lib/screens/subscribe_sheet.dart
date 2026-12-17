import 'dart:async';

import 'package:flutter/material.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/sky_bar.dart';

/// What her node will do for a community she subscribes to (Doc 44, R1).
/// Each line is there because the node does it: when distribution changes,
/// these are checked against Doc 43 again.
const subscribeDoes = [
  "Your node keeps part of this community's posts and media, and sends "
      'them to other subscribers.',
  'It works while your phone is off. Your node is meant to stay on all the '
      'time.',
  "It uses your node's upload, within the limits you set for it.",
  'You can pause or leave at any time, and it takes effect at once.',
];

/// The storage line, with her budget when the node has said it.
String subscribeStorageLine(CommunityBudget? budget) => budget == null
    ? "It uses your node's storage, up to your community budget, shared "
          'with your other communities.'
    : "It uses your node's storage, up to your community budget "
          '(${formatBytes(budget.budgetBytes)}), shared with your other '
          'communities.';

/// What others can learn.
const subscribeSeen =
    "Taking part can be seen, and it's tied to your public identity. The "
    'nodes yours works with can learn that your node carries this '
    "community, and which of its new posts' files it holds.";

/// Shown only while the node tells authors' nodes what it holds for them.
const subscribeTellsAuthors =
    'The nodes of people whose files your node holds are told that it '
    'holds them.';

const subscribeOpened =
    'What you open yourself is asked for separately from that automatic '
    'work, and is never announced. That makes it harder to tie to you. It '
    "doesn't make it impossible.";

/// What it signs for her.
const subscribeSigns = [
  "Your node signs some records with your identity, on its own. If two "
      "members' nodes vouch for yours because it helped them, you become a "
      'member. Those vouchers are public and name you.',
  'As a member, your node vouches for members whose nodes help yours. '
      'Those vouches are public. What your node received stays private.',
  "If you've become a member, leaving is public: your node signs a "
      "withdrawal other members' nodes will see.",
  'None of that is a post. Nothing is published as content under your '
      'name unless you post it.',
];

enum _Step { reading, asking, checking, active, refused, notChecked }

/// What Kim reads before her node starts working for a community (Doc 44,
/// R1). The node does nothing until she taps Subscribe, and the button
/// comes after everything the sheet says. After the tap it shows what the
/// node really did: Checking, then Active, or why not.
class SubscribeSheet extends StatefulWidget {
  const SubscribeSheet({
    super.key,
    required this.communities,
    required this.code,
    this.name,
    this.openBudget,
    this.tellsAuthors = true,
    this.checkEvery = const Duration(seconds: 5),
  });

  final Communities communities;

  /// The community's code, as she opened or scanned it.
  final String code;

  /// Its name, when the code carries one.
  final String? name;

  /// Opens the budget screen.
  final VoidCallback? openBudget;

  /// Whether the node tells authors' nodes which of their files it holds.
  /// The line about it stays only while it does.
  final bool tellsAuthors;

  /// How often the sheet asks the node how the check goes.
  final Duration checkEvery;

  @override
  State<SubscribeSheet> createState() => _SubscribeSheetState();
}

class _SubscribeSheetState extends State<SubscribeSheet> {
  _Step _step = _Step.reading;
  String? _refusal;
  String? _id;
  String? _name;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _name = widget.name;
    widget.communities.refresh();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _subscribe() async {
    setState(() {
      _step = _Step.asking;
      _refusal = null;
    });
    try {
      final sub = await widget.communities.subscribe(widget.code);
      if (!mounted) return;
      _id = sub.id;
      _name = sub.name;
      setState(() {
        _step = sub.state == SubscriptionState.checking
            ? _Step.checking
            : _Step.active;
      });
      if (_step == _Step.checking) {
        _timer = Timer.periodic(widget.checkEvery, (_) => _check());
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _step = _Step.refused;
        _refusal = describeError(e);
      });
    }
  }

  Future<void> _check() async {
    // While the phone can't reach the node, the node goes on checking on
    // its own; the sheet says so and keeps asking.
    if (await widget.communities.refresh() && mounted) _look();
  }

  /// Takes the step from what the node last said of this subscription.
  void _look() {
    final sub = widget.communities.find(_id!);
    setState(() {
      _step = switch (sub?.state) {
        null => _Step.notChecked,
        SubscriptionState.checking => _Step.checking,
        _ => _Step.active,
      };
    });
    if (_step != _Step.checking) _timer?.cancel();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final name = _name ?? 'this community';
    return Scaffold(
      appBar: SkyBar(AppBar(title: Text('Subscribe to $name'))),
      body: ListenableBuilder(
        listenable: widget.communities,
        builder: (context, _) {
          final c = widget.communities;
          return ListView(
            padding: const EdgeInsets.all(Space.m),
            children: [
              Text(
                'What your node will do',
                style: theme.textTheme.titleMedium,
              ),
              _Point(subscribeDoes[0]),
              _Point(subscribeDoes[1]),
              _Point(subscribeStorageLine(c.budget)),
              if (widget.openBudget != null)
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: TextButton(
                    onPressed: widget.openBudget,
                    child: const Text('Your community budget'),
                  ),
                ),
              _Point(subscribeDoes[2]),
              _Point(subscribeDoes[3]),
              const SizedBox(height: Space.l),
              Text('What others can learn', style: theme.textTheme.titleMedium),
              const _Point(subscribeSeen),
              if (widget.tellsAuthors) const _Point(subscribeTellsAuthors),
              const _Point(subscribeOpened),
              const SizedBox(height: Space.l),
              Text('What it signs for you', style: theme.textTheme.titleMedium),
              for (final line in subscribeSigns) _Point(line),
              const SizedBox(height: Space.l),
              ..._outcome(context, c),
            ],
          );
        },
      ),
    );
  }

  /// The button, or what came of tapping it.
  List<Widget> _outcome(BuildContext context, Communities c) {
    final theme = Theme.of(context);
    switch (_step) {
      case _Step.reading:
      case _Step.refused:
        return [
          if (_step == _Step.refused)
            Padding(
              padding: const EdgeInsets.only(bottom: Space.m),
              child: Text(
                'Not subscribed: $_refusal. Nothing was kept on your node.',
                style: TextStyle(color: theme.colorScheme.error),
              ),
            ),
          if (!c.reachable)
            const Padding(
              padding: EdgeInsets.only(bottom: Space.s),
              child: Text(
                '$cantReachNode Subscribing needs your node to check this '
                'community first, so it waits until your phone reaches it.',
              ),
            ),
          FilledButton(
            onPressed: c.reachable ? _subscribe : null,
            child: const Text('Subscribe'),
          ),
        ];
      case _Step.asking:
        return const [_Waiting('Asking your node…')];
      case _Step.checking:
        return [
          const _Waiting(
            "Checking: your node is reading this community's founding "
            'record. That takes at most 10 minutes.',
          ),
          if (c.stale)
            const Padding(
              padding: EdgeInsets.only(top: Space.s),
              child: Text(
                '$cantReachNode Your node goes on checking on its own.',
              ),
            ),
        ];
      case _Step.active:
        return [
          Text(
            'Subscribed. Your node has started.',
            style: theme.textTheme.titleMedium,
          ),
          const SizedBox(height: Space.s),
          FilledButton(
            onPressed: () => Navigator.maybePop(context),
            child: const Text('Done'),
          ),
        ];
      case _Step.notChecked:
        return [
          Text(
            "Not subscribed: your node couldn't check this community. "
            "Nobody answered for it, or its founding record didn't check. "
            'Nothing was kept on your node.',
            style: TextStyle(color: theme.colorScheme.error),
          ),
          const SizedBox(height: Space.s),
          OutlinedButton(
            onPressed: () => Navigator.maybePop(context),
            child: const Text('Close'),
          ),
        ];
    }
  }
}

class _Point extends StatelessWidget {
  const _Point(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: Space.s),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Padding(
            padding: EdgeInsets.only(top: 6, right: Space.s),
            child: Icon(Icons.circle, size: 6),
          ),
          Expanded(child: Text(text)),
        ],
      ),
    );
  }
}

class _Waiting extends StatelessWidget {
  const _Waiting(this.text);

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
