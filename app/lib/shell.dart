import 'package:flutter/material.dart';

import 'activity_notifications.dart';
import 'format.dart';
import 'node.dart';
import 'osp_codes.dart';
import 'screens/activity_screen.dart';
import 'screens/compose_screen.dart';
import 'screens/first_run_screen.dart';
import 'screens/front_page_tab.dart';
import 'screens/home_tab.dart';
import 'screens/node_summary_screen.dart';
import 'screens/search_screen.dart';
import 'screens/universe_tab.dart';
import 'screens/you_tab.dart';
import 'src/rust/api/osp.dart';
import 'widgets/node_mark.dart';
import 'widgets/sky_bar.dart';

/// The app's places (ADR 0031 §1, and its 2026-11-29 revision): the Front
/// Page only while its switch in Advanced is on.
enum Place { home, frontPage, universe, you }

/// Home, the Universe and You, with Post and Activity reachable from each.
class AppShell extends StatefulWidget {
  const AppShell({super.key, required this.node});

  final HomeNode node;

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> {
  Place _place = Place.home;

  HomeNode get _node => widget.node;

  /// Opens [screen] over this one, done once it's closed.
  Future<void> _open(Widget screen) async {
    await Navigator.of(context).push(MaterialPageRoute(builder: (_) => screen));
    _node.checkUnsent();
  }

  /// Opens an OSP code from a link, or says what's wrong with it.
  Future<void> _openCode(String text) async {
    final SharedCode code;
    try {
      code = findOspCode(text: text) ?? readOspCode(text: text);
    } catch (e) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(describeError(e))));
      return;
    }
    await openOspCode(context, _node, code);
  }

  void _go(Place place) {
    _node.watchingUniverse = place == Place.universe;
    if (place == Place.universe) _node.loadUniverse();
    setState(() => _place = place);
  }

  @override
  Widget build(BuildContext context) {
    final node = _node;
    if (node.firstRun) {
      return FirstRunScreen(
        node: node,
        onDone: () {
          _place = Place.universe;
          node.watchingUniverse = true;
          node.loadUniverse();
          node.finishFirstRun();
        },
      );
    }
    // A screen asked for the map, as asking how you're connected does.
    if (node.takeMapWanted() && _place != Place.universe) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _go(Place.universe);
      });
    }
    // An `osp:` link brought a code.
    if (node.takeCodeWanted() case final text?) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _openCode(text);
      });
    }
    // A notification asked for Activity.
    if (node.takeActivityWanted()) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _open(ActivityScreen(node: node, open: _open));
      });
    }
    // The warning that the node can't be reached was tapped.
    if (node.takeNodeWanted()) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _open(NodeSummaryScreen(node: node, open: _open));
      });
    }
    final online = node.reachability == Reachability.online;
    final waiting = switch (node.status) {
      null => 0,
      final s => unreadActivity(s, communities: node.frontPage),
    };
    // The Front Page turned off while it was open.
    if (_place == Place.frontPage && !node.frontPage) _place = Place.home;
    final places = [
      Place.home,
      if (node.frontPage) Place.frontPage,
      Place.universe,
      Place.you,
    ];
    final onSky = _place == Place.universe;
    // The Universe is night in both themes: its bars, cards and buttons
    // take the dark theme, so a light phone doesn't get a pale frame
    // round the sky.
    final shell = Scaffold(
      appBar: SkyBar(
        // On You, the stars of your own sky, which the bar joins.
        seed: _place == Place.you ? node.paired?.identity ?? 'sky' : 'sky',
        joinsSky: _place == Place.universe || _place == Place.you,
        light: Theme.of(context).brightness == Brightness.light,
        AppBar(
          title: Text(switch (_place) {
            Place.home => 'Home',
            Place.frontPage => 'Front Page',
            Place.universe => 'Universe',
            Place.you => 'You',
          }),
          actions: [
            NodeMark(
              reachability: node.reachability,
              onTap: () => _open(NodeSummaryScreen(node: node, open: _open)),
            ),
            if (_place != Place.you)
              IconButton(
                tooltip: 'Search',
                onPressed: () => _open(
                  SearchScreen(
                    node: node,
                    // The results lit up on the map (ADR 0035 §3).
                    onMap: () {
                      Navigator.of(context).pop();
                      _go(Place.universe);
                    },
                  ),
                ),
                icon: const Icon(Icons.search),
              ),
            IconButton(
              tooltip: 'Activity',
              onPressed: () => _open(ActivityScreen(node: node, open: _open)),
              icon: Badge(
                isLabelVisible: waiting > 0,
                // Held small with large text: the badge sits on the bell at
                // the screen's edge.
                label: Text(
                  '$waiting',
                  textScaler: MediaQuery.textScalerOf(
                    context,
                  ).clamp(maxScaleFactor: 1.3),
                ),
                child: const Icon(Icons.notifications_outlined),
              ),
            ),
          ],
        ),
      ),
      body: IndexedStack(
        index: _place.index,
        children: [
          HomeTab(
            node: node,
            open: _open,
            onExplore: () => _go(Place.universe),
          ),
          node.frontPage
              ? FrontPageTab(node: node, open: _open)
              : const SizedBox.shrink(),
          UniverseTab(node: node, open: _open),
          YouTab(node: node, open: _open),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        tooltip: online ? 'Post' : "Can't post while your node is unreachable",
        onPressed: online ? () => _open(ComposeScreen(node: node)) : null,
        backgroundColor: online ? null : Theme.of(context).disabledColor,
        icon: const Icon(Icons.edit),
        label: const Text('Post'),
      ),
      bottomNavigationBar: NavigationBar(
        selectedIndex: places.indexOf(_place),
        onDestinationSelected: (i) => _go(places[i]),
        destinations: [
          const NavigationDestination(
            icon: Icon(Icons.home_outlined),
            selectedIcon: Icon(Icons.home),
            label: 'Home',
          ),
          if (node.frontPage)
            const NavigationDestination(
              icon: Icon(Icons.explore_outlined),
              selectedIcon: Icon(Icons.explore),
              label: 'Front Page',
            ),
          const NavigationDestination(
            icon: Icon(Icons.auto_awesome_outlined),
            selectedIcon: Icon(Icons.auto_awesome),
            label: 'Universe',
          ),
          const NavigationDestination(
            icon: Icon(Icons.person_outline),
            selectedIcon: Icon(Icons.person),
            label: 'You',
          ),
        ],
      ),
    );
    // Always wrapped, so changing place keeps each tab's state.
    return Theme(data: onSky ? ospNight : Theme.of(context), child: shell);
  }
}
