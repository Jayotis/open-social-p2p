import 'package:flutter/material.dart';

import '../communities.dart';
import '../community_words.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/community_check.dart';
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

enum _Step { reading, asking, lost, checking, subscribed, over, notChecked }

/// What Kim reads before her node starts working for a community (Doc 44,
/// R1), and the nodes it will ask for it. The node does nothing until she
/// taps Subscribe, and the button comes after everything the sheet says.
/// After the tap, what the node really does takes the place of all that, so
/// it's in view from its start, with what she can do kept at the foot: whom
/// it asked and what each did, then that she's subscribed, or why not.
class SubscribeSheet extends StatefulWidget {
  const SubscribeSheet({
    super.key,
    required this.communities,
    required this.code,
    this.name,
    this.openBudget,
    this.onLook,
  });

  final Communities communities;

  /// The community's code, as she opened or scanned it.
  final CommunityCode code;

  /// Its name, when the code carries one.
  final String? name;

  /// Opens the budget screen.
  final VoidCallback? openBudget;

  /// Shows her the community without subscribing, from one of the nodes in
  /// the code it's given.
  final void Function(CommunityCode code)? onLook;

  @override
  State<SubscribeSheet> createState() => _SubscribeSheetState();
}

class _SubscribeSheetState extends State<SubscribeSheet> {
  /// The nodes to ask, in that order: those the code names, then hers.
  late List<String> _nodes = widget.code.nodes;
  final _another = TextEditingController();
  String? _wrong;

  /// She tapped Subscribe, and the node hasn't refused.
  bool _sent = false;

  /// The request came back, with an answer or with [_error].
  bool _answered = false;
  String? _error;

  final _reading = ScrollController();
  _Step _was = _Step.reading;

  String get _id => widget.code.id;

  /// Her node carries it, so there's nothing to look at elsewhere.
  bool get _hers {
    final sub = widget.communities.find(_id);
    return sub != null && !sub.isNew;
  }

  @override
  void dispose() {
    _another.dispose();
    _reading.dispose();
    super.dispose();
  }

  /// Takes what she typed in the field into the list. False if it can't be:
  /// the field says why.
  Future<bool> _addNode() async {
    final text = _another.text.trim();
    if (text.isEmpty) return true;
    final (all, wrong) = await readContacts(
      widget.communities,
      _id,
      text,
      have: _nodes,
    );
    if (!mounted) return false;
    setState(() {
      _wrong = wrong;
      if (all != null) {
        _nodes = all;
        _another.clear();
      }
    });
    return all != null;
  }

  Future<void> _subscribe() async {
    // A code she typed and didn't add is one she wants asked.
    if (!await _addNode() || !mounted) return;
    setState(() {
      _sent = true;
      _answered = false;
      _error = null;
    });
    String? error;
    try {
      await widget.communities.subscribe(CommunityCode(_id, _nodes));
    } catch (e) {
      error = describeError(e);
      // The node may have begun and the answer been lost, so it's asked what
      // it has before anything is said.
      await widget.communities.refresh();
    }
    if (!mounted) return;
    setState(() {
      _answered = true;
      _error = error;
    });
    // A refusal can come before the sheet showed anything else.
    if (error != null) _toButton();
  }

  /// Back to the button, with every node asked so far still in the list.
  void _again(CommunityCheck check) => setState(() {
    _nodes = [
      ..._nodes,
      for (final c in check.contacts)
        if (!_nodes.contains(c.code)) c.code,
    ];
    _sent = false;
    _error = null;
  });

  /// Where it stands, from what the node last said and nothing else.
  _Step _step(Communities c) {
    if (!_sent) return _Step.reading;
    final sub = c.find(_id);
    if (sub != null) {
      if (sub.state == SubscriptionState.checking) return _Step.checking;
      // One she had paused shows so until the node has resumed it.
      if (sub.state == SubscriptionState.active || _answered) {
        return _Step.subscribed;
      }
      return _Step.asking;
    }
    final check = c.checkOf(_id);
    if (check != null) return _Step.over;
    if (!_answered) return _Step.asking;
    if (c.stale) return _Step.lost;
    return _error != null ? _Step.reading : _Step.notChecked;
  }

  /// Back from a tap on Subscribe, she's where she was: at the button, with
  /// why it was refused over it.
  void _toButton() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (_reading.hasClients) {
      _reading.jumpTo(_reading.position.maxScrollExtent);
    }
  });

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    return ListenableBuilder(
      listenable: c,
      builder: (context, _) {
        final step = _step(c);
        final back = step == _Step.reading && _was != _Step.reading;
        if (back) _toButton();
        _was = step;
        final name = c.find(_id)?.name ?? widget.name ?? 'this community';
        final (shown, actions) = _outcome(context, c, step);
        return KeepCurrent(
          communities: c,
          // An older node tells of no check, so the sheet asks for itself.
          checking: const {
            _Step.asking,
            _Step.lost,
            _Step.checking,
          }.contains(step),
          child: Scaffold(
            appBar: SkyBar(AppBar(title: Text('Subscribe to $name'))),
            body: step == _Step.reading
                ? _disclosures(context, c, shown)
                : ListView(
                    // Each step from its start, however far she scrolled.
                    key: ValueKey(step),
                    padding: const EdgeInsets.all(Space.m),
                    children: shown,
                  ),
            bottomNavigationBar: _foot(c, step, actions),
          ),
        );
      },
    );
  }

  /// All she reads before subscribing, then the [button].
  Widget _disclosures(
    BuildContext context,
    Communities c,
    List<Widget> button,
  ) {
    final theme = Theme.of(context);
    return SingleChildScrollView(
      controller: _reading,
      padding: const EdgeInsets.all(Space.m),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.onLook case final look?
              when _nodes.isNotEmpty && !_hers) ...[
            const Text(lookFirstWords),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                onPressed: c.reachable
                    ? () => look(
                        CommunityCode(
                          _id,
                          _nodes,
                          widget.code.post,
                          widget.code.reply,
                        ),
                      )
                    : null,
                child: const Text('Look first'),
              ),
            ),
            const SizedBox(height: Space.m),
          ],
          Text('What your node will do', style: theme.textTheme.titleMedium),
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
          const _Point(subscribeOpened),
          const SizedBox(height: Space.l),
          Text('What it signs for you', style: theme.textTheme.titleMedium),
          for (final line in subscribeSigns) _Point(line),
          const SizedBox(height: Space.l),
          ...button,
        ],
      ),
    );
  }

  Widget? _foot(Communities c, _Step step, List<Widget> actions) {
    final check = c.checkOf(_id);
    if (step == _Step.checking && check != null) {
      return CheckActions(communities: c, check: check);
    }
    return actions.isEmpty ? null : ActionBar(actions: actions);
  }

  /// What came of tapping the button, and what she can do about it. While
  /// she reads: the nodes to ask and the button.
  (List<Widget>, List<Widget>) _outcome(
    BuildContext context,
    Communities c,
    _Step step,
  ) {
    final theme = Theme.of(context);
    switch (step) {
      case _Step.reading:
        return (
          [
            ..._nodesToAsk(context),
            const SizedBox(height: Space.l),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.m),
                child: Text(
                  'Not subscribed: $_error. Nothing was kept on your node.',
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
          ],
          const [],
        );
      case _Step.asking:
        return (const [Working('Asking your node…')], const []);
      case _Step.lost:
        return (
          const [
            Working(
              '$cantReachNode It may have begun before that: this shows what '
              'it did once your phone reaches it.',
            ),
          ],
          const [],
        );
      case _Step.checking:
        final check = c.checkOf(_id);
        if (check != null) {
          return ([OpenCheck(communities: c, check: check)], const []);
        }
        // One she had before, or an older node, which doesn't say how a
        // check goes.
        final sub = c.find(_id)!;
        if (sub.noNodeToAsk) {
          return (
            [
              Text(checkingAgainWords(sub)),
              const SizedBox(height: Space.s),
              Text(conditionWords(CommunityCondition.noNodeToAsk, sub)),
            ],
            [
              FilledButton(
                onPressed: () => setState(() => _sent = false),
                child: const Text('Ask another node'),
              ),
            ],
          );
        }
        final again = sub.check?.afterPause ?? false;
        return (
          [
            Working(again ? checkingAgainWords(sub) : checkingWords),
            if (!c.reachable)
              const Padding(
                padding: EdgeInsets.only(top: Space.s),
                child: Text(stillCheckingWords),
              ),
          ],
          const [],
        );
      case _Step.subscribed:
        final served = c.servedCheck(_id);
        return (
          [
            Text(
              c.find(_id)?.state == SubscriptionState.paused
                  ? "You're subscribed, and it's paused."
                  : 'Subscribed. Your node has started.',
              style: theme.textTheme.titleMedium,
            ),
            if (served != null) ...[
              const SizedBox(height: Space.m),
              ServedCheck(served),
            ],
          ],
          [
            FilledButton(
              onPressed: () => Navigator.maybePop(context),
              child: const Text('Done'),
            ),
          ],
        );
      case _Step.over:
        final check = c.checkOf(_id)!;
        return (
          [OverCheck(check)],
          [
            FilledButton(
              onPressed: () => _again(check),
              child: const Text('Subscribe again'),
            ),
            OutlinedButton(
              onPressed: () => Navigator.maybePop(context),
              child: const Text('Close'),
            ),
          ],
        );
      case _Step.notChecked:
        return (
          [
            Text(
              "Not subscribed: your node couldn't check this community. "
              "Nobody answered for it, or its founding record didn't check. "
              'Nothing was kept on your node.',
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ],
          [
            OutlinedButton(
              onPressed: () => Navigator.maybePop(context),
              child: const Text('Close'),
            ),
          ],
        );
    }
  }

  /// The nodes her node will ask, and a field for another.
  List<Widget> _nodesToAsk(BuildContext context) {
    return [
      Text('Nodes to ask', style: Theme.of(context).textTheme.titleMedium),
      const SizedBox(height: Space.s),
      Text(
        _nodes.isEmpty
            ? "This code names no node to ask for the community. Add the code "
                  'of one that carries it, unless your node has it from '
                  'before.'
            : 'Your node asks these nodes for the community, one at a time, '
                  'until one sends it.',
      ),
      for (final node in _nodes)
        ListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.dns_outlined),
          title: Text(nodeName(node)),
          trailing: IconButton(
            icon: const Icon(Icons.close),
            tooltip: "Don't ask ${nodeName(node)}",
            onPressed: () => setState(() {
              _nodes = [
                for (final n in _nodes)
                  if (n != node) n,
              ];
            }),
          ),
        ),
      if (_nodes.length < maxContacts)
        TextField(
          controller: _another,
          decoration: InputDecoration(
            labelText: "Another node's code",
            errorText: _wrong,
            suffixIcon: IconButton(
              icon: const Icon(Icons.add),
              tooltip: 'Add this node',
              onPressed: _addNode,
            ),
          ),
          onChanged: (_) => setState(() => _wrong = null),
          onSubmitted: (_) => _addNode(),
        )
      else
        const Text('That is the most one check asks: $maxContacts nodes.'),
    ];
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
