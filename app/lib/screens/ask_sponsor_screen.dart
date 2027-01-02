import 'package:flutter/material.dart';

import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../widgets/empty_state.dart';
import '../widgets/person_avatar.dart';
import '../widgets/sky_bar.dart';

/// Longest note that goes with a request, as her node takes it.
const maxSponsorNote = 200;

/// Asks somebody to sponsor her [post] in a community (Doc 46, R5): one
/// person, with a note. Comes back with the request, or null.
Future<SponsorAsk?> askSponsor(
  BuildContext context,
  HomeNode node, {
  required String community,
  required String name,
  required Post post,
}) => Navigator.of(context).push(
  MaterialPageRoute<SponsorAsk>(
    builder: (_) => AskSponsorScreen(
      node: node,
      community: community,
      name: name,
      post: post,
    ),
  ),
);

class AskSponsorScreen extends StatefulWidget {
  const AskSponsorScreen({
    super.key,
    required this.node,
    required this.community,
    required this.name,
    required this.post,
  });

  final HomeNode node;
  final String community;

  /// The community's.
  final String name;
  final Post post;

  @override
  State<AskSponsorScreen> createState() => _AskSponsorScreenState();
}

class _AskSponsorScreenState extends State<AskSponsorScreen> {
  List<PossibleSponsor>? _people;
  String? _error;
  PossibleSponsor? _whom;
  final _note = TextEditingController();
  bool _asking = false;
  String? _refused;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    setState(() => _error = null);
    try {
      final people = await widget.node.app.communitySponsors(
        id: widget.community,
      );
      if (mounted) setState(() => _people = people);
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    }
  }

  Future<void> _ask(PossibleSponsor whom) async {
    final navigator = Navigator.of(context);
    setState(() {
      _asking = true;
      _refused = null;
    });
    SponsorAsk? ask;
    Object? refused;
    try {
      ask = await widget.node.app.communityAskSponsor(
        id: widget.community,
        post: widget.post.id,
        sponsor: whom.identity,
        note: _note.text.trim(),
      );
    } catch (e) {
      refused = e;
    }
    // If she went back meanwhile, the line under her post shows it. If only
    // the answer got lost, her node has the request.
    final made = await _made();
    if (!mounted) return;
    if (ask ?? made case final ask?) return navigator.pop(ask);
    setState(() {
      _asking = false;
      _refused = "Couldn't ask ${whom.name}: ${describeError(refused!)}";
    });
  }

  /// Her request here as her node has it now, if one is open.
  Future<SponsorAsk?> _made() async {
    try {
      final places = await widget.node.readPlaces(widget.post.id);
      final here = places.where((p) => p.id == widget.community).firstOrNull;
      return here != null && askOpen(here) ? here.ask : null;
    } catch (e) {
      debugPrint("Couldn't ask where a post stands: $e");
      return null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final people = _people;
    return Scaffold(
      appBar: SkyBar(AppBar(title: const Text('Ask for a sponsor'))),
      body: _error != null
          ? NotGivenPeople(error: _error!, onAgain: _load)
          : people == null
          ? const Center(child: CircularProgressIndicator())
          : people.isEmpty
          ? ListView(
              children: [
                EmptyState(
                  icon: Icons.groups_outlined,
                  message: nobodyToAskWords(widget.name),
                ),
              ],
            )
          : _form(context, people),
    );
  }

  Widget _form(BuildContext context, List<PossibleSponsor> people) {
    final whom = _whom;
    final text = Theme.of(context).textTheme;
    final quote = widget.post.text.trim();
    return ListenableBuilder(
      listenable: widget.node,
      builder: (context, _) {
        final online = widget.node.reachability == Reachability.online;
        return ListView(
          padding: const EdgeInsets.all(Space.m),
          children: [
            Text(needsSponsorWords(widget.name)),
            if (quote.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: Space.s),
                child: Text(
                  '“$quote”',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: text.bodyMedium?.copyWith(fontStyle: FontStyle.italic),
                ),
              ),
            const SizedBox(height: Space.m),
            Text('Whom do you ask?', style: text.titleMedium),
            RadioGroup<PossibleSponsor>(
              groupValue: whom,
              onChanged: (p) {
                if (!_asking) setState(() => _whom = p);
              },
              child: Column(
                children: [
                  for (final p in people)
                    RadioListTile<PossibleSponsor>(
                      contentPadding: EdgeInsets.zero,
                      value: p,
                      title: Text(p.name),
                      subtitle: p.followed
                          ? const Text('You follow them')
                          : null,
                      secondary: PersonAvatar(
                        node: widget.node,
                        name: p.name,
                        identity: p.identity,
                        picture: p.picture,
                        radius: 18,
                      ),
                    ),
                ],
              ),
            ),
            const SizedBox(height: Space.s),
            TextField(
              controller: _note,
              enabled: !_asking,
              maxLength: maxSponsorNote,
              minLines: 1,
              maxLines: 4,
              decoration: const InputDecoration(
                labelText: 'A note for them, if you like',
              ),
            ),
            if (whom != null) ...[
              const SizedBox(height: Space.s),
              Text(askingTellsWords(whom.name)),
            ],
            if (_refused case final refused?)
              Padding(
                padding: const EdgeInsets.only(top: Space.m),
                child: Text(
                  refused,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
            if (!online)
              const Padding(
                padding: EdgeInsets.only(top: Space.m),
                child: Text(sponsorLaterWords),
              ),
            const SizedBox(height: Space.m),
            FilledButton(
              onPressed: whom == null || _asking || !online
                  ? null
                  : () => _ask(whom),
              child: Text(
                _asking
                    ? 'Asking…'
                    : whom == null
                    ? 'Ask'
                    : 'Ask ${whom.name}',
              ),
            ),
          ],
        );
      },
    );
  }
}

/// Her node couldn't say whom she can ask.
class NotGivenPeople extends StatelessWidget {
  const NotGivenPeople({super.key, required this.error, required this.onAgain});

  final String error;
  final VoidCallback onAgain;

  @override
  Widget build(BuildContext context) => ListView(
    children: [
      EmptyState(
        icon: Icons.cloud_off,
        message: "Couldn't ask your node: $error",
        action: FilledButton(
          onPressed: onAgain,
          child: const Text('Try again'),
        ),
      ),
    ],
  );
}
