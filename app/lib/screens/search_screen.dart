import 'package:flutter/material.dart';

import '../format.dart';
import '../node.dart';
import '../search_lights.dart';
import '../src/rust/api/osp.dart';
import '../widgets/person_tile.dart';
import '../widgets/post_card.dart';
import '../widgets/sky_bar.dart';

/// Looks through the posts and profiles your node holds: from those you
/// follow, and from the directories it reads (ADR 0015). It's only that node's
/// copy: nothing leaves it. The results can be shown on the map, which
/// lights the regions holding them (ADR 0035 §3), and the map back here.
class SearchScreen extends StatefulWidget {
  const SearchScreen({super.key, required this.node, this.words, this.onMap});

  final HomeNode node;

  /// Searched for at once, as when coming back from the map.
  final String? words;

  /// Shows the Universe, once the results are lit up there. None where
  /// the map can't be reached from.
  final VoidCallback? onMap;

  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  final _words = TextEditingController();
  final _box = FocusNode();

  /// The latest search. FutureBuilder drops the answer to an earlier one.
  Future<Found>? _found;

  /// What the latest search was for, unless it failed.
  String? _searched;

  /// The latest search's results, once they came.
  Found? _results;

  @override
  void initState() {
    super.initState();
    final words = widget.words;
    if (words != null && words.trim().isNotEmpty) {
      _words.text = words;
      _search();
    }
  }

  @override
  void dispose() {
    _words.dispose();
    _box.dispose();
    super.dispose();
  }

  void _search() {
    final words = _words.text.trim();
    if (words.isEmpty) return;
    final found = widget.node.app.search(words: words, limit: 50).then((f) {
      widget.node.readNow(f.posts);
      return f;
    });
    // FutureBuilder listens from the next frame, and shows an error that came
    // before it, so that isn't an unhandled one.
    found.then<void>(
      (f) {
        if (mounted && identical(found, _found)) setState(() => _results = f);
      },
      onError: (Object _) {
        if (identical(found, _found)) _searched = null;
      },
    );
    setState(() {
      _found = found;
      _searched = words;
      _results = null;
    });
  }

  /// Searches if there's something new to look for. Otherwise asking again
  /// would only show the same list, so it gets the box ready for another word.
  void _pressed() {
    final words = _words.text.trim();
    if (words.isNotEmpty && words != _searched) {
      _box.unfocus();
      _search();
      return;
    }
    _words.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _words.text.length,
    );
    _box.requestFocus();
  }

  /// Lights the results up on the map and goes there.
  void _showOnMap(Found found) {
    widget.node.showSearch(SearchLights(_searched ?? _words.text, found));
    widget.onMap!();
  }

  @override
  Widget build(BuildContext context) {
    final results = _results;
    final mappable =
        widget.onMap != null &&
        results != null &&
        (results.people.isNotEmpty || results.posts.isNotEmpty);
    return Scaffold(
      appBar: SkyBar(
        AppBar(
          title: TextField(
            controller: _words,
            focusNode: _box,
            autofocus: widget.words == null,
            textInputAction: TextInputAction.search,
            decoration: const InputDecoration(
              hintText: 'Search your node',
              border: InputBorder.none,
            ),
            onSubmitted: (_) => _search(),
          ),
          actions: [
            IconButton(
              tooltip: 'Search',
              onPressed: _pressed,
              icon: const Icon(Icons.search),
            ),
            if (mappable)
              IconButton(
                tooltip: 'Show on the map',
                onPressed: () => _showOnMap(results),
                icon: const Icon(Icons.map_outlined),
              ),
          ],
        ),
      ),
      body: _found == null
          ? const _Message(
              "Finds posts and people your node already holds, from "
              "those you follow and the people it has found. It only looks "
              "on your node, so nobody sees what you search for.",
            )
          : FutureBuilder<Found>(
              future: _found,
              builder: (context, found) {
                if (found.connectionState != ConnectionState.done) {
                  return const Center(child: CircularProgressIndicator());
                }
                if (found.hasError) {
                  return _Message(describeError(found.error!));
                }
                return _Results(node: widget.node, found: found.data!);
              },
            ),
    );
  }
}

class _Results extends StatelessWidget {
  const _Results({required this.node, required this.found});

  final HomeNode node;
  final Found found;

  @override
  Widget build(BuildContext context) {
    if (found.people.isEmpty && found.posts.isEmpty) {
      return const _Message("Nothing on your node matches.");
    }
    return ListView(
      padding: const EdgeInsets.only(bottom: 24),
      children: [
        if (found.people.isNotEmpty) const _Heading('People'),
        for (final person in found.people)
          PersonTile(node: node, person: person),
        if (found.posts.isNotEmpty) const _Heading('Posts'),
        for (final post in found.posts) PostCard(node: node, post: post),
      ],
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
      child: Text(text, style: Theme.of(context).textTheme.titleMedium),
    );
  }
}

class _Message extends StatelessWidget {
  const _Message(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Text(text, textAlign: TextAlign.center),
      ),
    );
  }
}
