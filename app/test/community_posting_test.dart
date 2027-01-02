import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/compose_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';
import 'package:osp_app/widgets/post_card.dart';

import 'community_fixture.dart';
import 'plain_words.dart';

/// Her node, as far as posting to communities goes (Doc 46, R4).
class PostingNode extends FakeApp {
  /// Where she could post. Null on a node from before communities took posts.
  List<CommunityDestination>? destinations = [];

  /// What was published, each with the communities it goes to.
  final published = <(String, List<String>)>[];

  /// How often the one that's kept was sent again as it is, and discarded.
  int continued = 0;
  int discards = 0;
  final sending = StreamController<PostProgress>.broadcast();

  /// What it says at once, before the phone has drawn that it's on its way.
  PostProgress? atOnce;
  UnsentPost? pending;

  /// Where her post stands, by community.
  List<PostInCommunity> places = [];
  final asked = <String>[];

  /// What placing, taking back or taking out fails with.
  Object? refuses;

  /// The node signed it just before it was told not to.
  bool signedMeanwhile = false;

  @override
  Future<List<CommunityDestination>> communityDestinations({
    String? post,
  }) async {
    final all = destinations;
    if (all == null) throw Exception('unknown request');
    return [
      for (final to in all)
        CommunityDestination(
          id: to.id,
          name: to.name,
          may: post != null && places.any((p) => p.id == to.id)
              ? CommunityMayPost.there
              : to.may,
          profile: to.profile,
        ),
    ];
  }

  @override
  UnsentPost? pendingPost() => pending;

  @override
  Future<UnsentStatus?> unsentStatus() async => null;

  @override
  Stream<PostProgress> continuePost() {
    continued++;
    return sending.stream;
  }

  @override
  Future<bool> discardPost() async {
    discards++;
    pending = null;
    return true;
  }

  @override
  Stream<PostProgress> post({
    required String text,
    required List<String> files,
  }) {
    published.add((text, const []));
    return sending.stream;
  }

  @override
  Stream<PostProgress> postInCommunities({
    required String text,
    required List<String> files,
    required List<String> communities,
  }) {
    published.add((text, communities));
    final said = atOnce;
    return said == null ? sending.stream : Stream.value(said);
  }

  @override
  Future<List<Post>> feed({required int limit}) async => [];

  void _stands(String id, PostInState state, {PostWaitsFor? why}) {
    final name =
        destinations?.where((d) => d.id == id).firstOrNull?.name ??
        places.firstWhere((p) => p.id == id).name;
    places = [
      for (final p in places)
        if (p.id != id) p,
      PostInCommunity(
        id: id,
        name: name,
        state: state,
        why: why,
        paused: false,
      ),
    ];
  }

  @override
  Future<List<PostInCommunity>> postPlaces({required String post}) async =>
      places;

  /// It did what it was asked, and the answer got lost on the way.
  bool answerLost = false;

  /// The post that waits was taken out before.
  bool wasTakenOut = false;

  @override
  Future<void> communityPlace({
    required String id,
    required String post,
  }) async {
    asked.add('place $id');
    if (refuses case final e?) throw e;
    _stands(id, PostInState.waiting, why: PostWaitsFor.anotherNode);
    if (answerLost) throw Exception('the connection was lost');
  }

  @override
  Future<void> communityDontPlace({
    required String id,
    required String post,
  }) async {
    asked.add("don't place $id");
    if (signedMeanwhile) {
      _stands(id, PostInState.unconfirmed);
      throw Exception('too late');
    }
    if (wasTakenOut) {
      _stands(id, PostInState.takenOut);
    } else {
      places = [
        for (final p in places)
          if (p.id != id) p,
      ];
    }
    if (answerLost) throw Exception('the connection was lost');
  }

  @override
  Future<void> communityTakeOut({
    required String id,
    required String post,
  }) async {
    asked.add('take out $id');
    if (refuses case final e?) throw e;
    _stands(id, PostInState.takenOut);
  }
}

CommunityDestination to(
  String name, {
  CommunityMayPost may = CommunityMayPost.yes,
  CommunityShowsProfile profile = CommunityShowsProfile.notAsked,
}) => CommunityDestination(
  id: name.toLowerCase(),
  name: name,
  may: may,
  profile: profile,
);

PostInCommunity stands(
  PostInState state, {
  PostWaitsFor? why,
  int? until,
  String name = 'Gardeners',
  bool paused = false,
}) => PostInCommunity(
  id: name.toLowerCase(),
  name: name,
  state: state,
  why: why,
  untilMs: until,
  paused: paused,
);

/// The node has published it.
PostProgress out(String id) => PostProgress(
  stage: PostStage.done,
  sent: 0,
  total: 0,
  message: id,
  kept: false,
  noContact: false,
);

void main() {
  late Directory root;
  late PostingNode app;
  late HomeNode node;

  setUp(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('osp/background_upload'),
          (call) async => null,
        );
    root = Directory.systemTemp.createTempSync('community_posting_test');
    app = PostingNode();
    node =
        HomeNode.forTests(
            app,
            UploadsFolder(
              Directory('${root.path}/uploads'),
              pickerDir: Directory('${root.path}/cache'),
            ),
          )
          ..paired = const NodeInfo(name: 'Kim', identity: 'id-Kim', paired: '')
          ..frontPage = true
          ..reachability = Reachability.online;
  });
  tearDown(() => root.deleteSync(recursive: true));

  Future<void> compose(WidgetTester tester, {UnsentPost? unsent}) async {
    phoneSized(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeScreen(node: node, unsent: unsent),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  final add = find.text('Add a community');

  Future<void> send(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Post'));
    // Its files move to the app's own folder first, on the real disk.
    for (var i = 0; i < 100 && app.published.isEmpty; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      await tester.pump();
    }
  }

  group('a new post', () {
    testWidgets('goes to her profile alone unless she adds a community', (
      tester,
    ) async {
      app.destinations = [to('Gardeners')];
      await compose(tester);
      expect(find.text('Where'), findsOneWidget);
      expect(find.text('Your profile'), findsOneWidget);
      expect(find.text('Gardeners'), findsNothing);
      expect(find.text(alsoOnProfileWords), findsNothing);
      await send(tester, 'Tomatoes, #gardening');
      expect(app.published, hasLength(1));
      expect(app.published.single.$2, isEmpty);
    });

    testWidgets('has nothing to choose where she subscribes to none, or her '
        'node is from before', (tester) async {
      for (final none in [<CommunityDestination>[], null]) {
        app.destinations = none;
        await compose(tester);
        expect(find.text('Where'), findsNothing);
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('can be added where she may post, and the list says why not '
        'elsewhere', (tester) async {
      app.destinations = [
        to('Birds', may: CommunityMayPost.needsSponsor),
        to('Clouds', may: CommunityMayPost.paused),
        to('Gardeners'),
        to('Rivers', may: CommunityMayPost.settling),
      ];
      await compose(tester);
      await tester.tap(add);
      await tester.pumpAndSettle();
      expectPlainWords(tester);
      for (final d in app.destinations!) {
        final tile = tester.widget<ListTile>(
          find.ancestor(
            of: find.text(mayPostWords(d.may)),
            matching: find.byType(ListTile),
          ),
        );
        expect(tile.enabled, canAdd(d.may), reason: d.name);
      }
      // Those she can post in come first.
      double top(String name) => tester.getTopLeft(find.text(name)).dy;
      expect(top('Gardeners'), lessThan(top('Birds')));
      expect(top('Rivers'), lessThan(top('Birds')));
    });

    testWidgets('is added once she has read what goes along', (tester) async {
      app.destinations = [to('Gardeners')];
      await compose(tester);
      for (final answer in ['Cancel', 'Add it']) {
        await tester.tap(add);
        await tester.pumpAndSettle();
        await tester.tap(find.text('Gardeners'));
        await tester.pumpAndSettle();
        expect(find.text(profileGoesWords), findsOneWidget);
        expectPlainWords(tester);
        await tester.tap(find.text(answer));
        await tester.pumpAndSettle();
        expect(
          find.widgetWithText(Chip, 'Gardeners'),
          answer == 'Add it' ? findsOneWidget : findsNothing,
        );
      }
      expect(find.text(alsoOnProfileWords), findsOneWidget);
      await send(tester, 'Tomatoes are in');
      expect(app.published.single.$1, 'Tomatoes are in');
      expect(app.published.single.$2, ['gardeners']);
    });

    testWidgets('needs no word about her profile where it goes already', (
      tester,
    ) async {
      app.destinations = [
        to('Gardeners', profile: CommunityShowsProfile.posted),
        to('Birds', profile: CommunityShowsProfile.yes),
      ];
      await compose(tester);
      for (final name in ['Gardeners', 'Birds']) {
        await tester.tap(add);
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(ListTile, name));
        await tester.pumpAndSettle();
        expect(find.byType(AlertDialog), findsNothing);
        expect(find.widgetWithText(Chip, name), findsOneWidget);
      }
    });

    testWidgets('is not added twice, and can be taken off again', (
      tester,
    ) async {
      app.destinations = [
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      await compose(tester);
      await tester.tap(add);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Gardeners'));
      await tester.pumpAndSettle();
      await tester.tap(add);
      await tester.pumpAndSettle();
      expect(find.text('Added'), findsOneWidget);
      expect(
        tester
            .widget<ListTile>(find.widgetWithText(ListTile, 'Gardeners'))
            .enabled,
        false,
      );
      await tester.tapAt(const Offset(20, 20));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Not in Gardeners'));
      await tester.pumpAndSettle();
      await send(tester, 'Only for my own');
      expect(app.published.single.$2, isEmpty);
    });

    testWidgets('with the Front Page switched off has nothing of communities', (
      tester,
    ) async {
      app.destinations = [to('Gardeners')];
      node.frontPage = false;
      await compose(tester);
      expect(find.text('Where'), findsNothing);
    });

    testWidgets('that her node refused can be changed and posted again', (
      tester,
    ) async {
      app.destinations = [
        to('Birds', profile: CommunityShowsProfile.posted),
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      await compose(tester);
      for (final name in ['Birds', 'Gardeners']) {
        await tester.tap(add);
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(ListTile, name));
        await tester.pumpAndSettle();
      }
      await send(tester, 'Tomatoes are in');
      void refused() {
        app
          ..pending = const UnsentPost(
            text: 'Tomatoes are in',
            files: [],
            started: '2026-12-01T00:00:00Z',
            communities: ['birds', 'gardeners'],
          )
          ..sending.add(
            const PostProgress(
              stage: PostStage.failed,
              sent: 0,
              total: 0,
              message: "you aren't subscribed to one of them",
              kept: true,
              noContact: false,
            ),
          );
      }

      refused();
      await tester.pumpAndSettle();
      expect(find.textContaining("aren't subscribed"), findsOneWidget);
      // As it was it's sent on, and not as a new one.
      await tester.tap(find.widgetWithText(FilledButton, 'Post'));
      await tester.pump();
      expect((app.continued, app.discards), (1, 0));
      // It's Birds that she left meanwhile, which her node doesn't say.
      app.destinations = [
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      refused();
      await tester.pumpAndSettle();
      expect(
        find.text(
          "Couldn't post: you don't subscribe to Birds any more. Take it off, "
          'and post again.',
        ),
        findsOneWidget,
      );
      expectPlainWords(tester);

      // Without Birds, and with other words, it's another one.
      await tester.tap(find.byTooltip('Not in Birds'));
      await tester.pumpAndSettle();
      app.published.clear();
      await send(tester, 'Tomatoes are in, and beans');
      expect((app.continued, app.discards), (1, 1));
      expect(app.published.single.$1, 'Tomatoes are in, and beans');
      expect(app.published.single.$2, ['gardeners']);
    });

    testWidgets('the keyboard goes from over why it was refused', (
      tester,
    ) async {
      app
        ..destinations = [to('Birds', profile: CommunityShowsProfile.posted)]
        ..atOnce = const PostProgress(
          stage: PostStage.failed,
          sent: 0,
          total: 0,
          message: 'the disk is full',
          kept: true,
          noContact: false,
        );
      await compose(tester);
      await tester.tap(add);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(ListTile, 'Birds'));
      await tester.pumpAndSettle();
      await tester.showKeyboard(find.byType(TextField));
      await send(tester, 'Tomatoes are in');
      await tester.pumpAndSettle();
      expect(find.text("Couldn't post: the disk is full"), findsOneWidget);
      expect(tester.testTextInput.isVisible, false);
    });

    testWidgets('that did not finish still goes where it was to', (
      tester,
    ) async {
      app
        ..destinations = [to('Gardeners')]
        ..pending = const UnsentPost(
          text: 'Tomatoes are in',
          files: [],
          started: '2026-12-01T00:00:00Z',
          communities: ['gardeners'],
        );
      await compose(tester, unsent: app.pending);
      expect(find.widgetWithText(Chip, 'Gardeners'), findsOneWidget);
      // On its way: where it goes can't change.
      expect(app.continued, 1);
      expect(app.published, isEmpty);
      expect(find.byTooltip('Not in Gardeners'), findsNothing);
      expect(
        tester.widget<ActionChip>(find.byType(ActionChip)).onPressed,
        null,
      );
    });
  });

  group("a community's page", () {
    Future<void> open(WidgetTester tester) async {
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('New post'));
      await tester.pumpAndSettle();
    }

    testWidgets('starts a post for there', (tester) async {
      app.destinations = [to('Birds'), to('Gardeners')];
      await open(tester);
      expect(find.text(profileGoesWords), findsOneWidget);
      await tester.tap(find.text('Add it'));
      await tester.pumpAndSettle();
      expect(find.widgetWithText(Chip, 'Gardeners'), findsOneWidget);
      await send(tester, 'Tomatoes are in');
      expect(app.published.single.$1, 'Tomatoes are in');
      expect(app.published.single.$2, ['gardeners']);

      // Once it's out she sees it in the list, with nothing to tap first.
      app
        ..posts = ((_, _, _) => CommunityPostsPage(posts: [posted('tomatoes')]))
        ..places = [stands(PostInState.unconfirmed)]
        ..sending.add(out('tomatoes'));
      await tester.pumpAndSettle();
      expect(find.byType(ComposeScreen), findsNothing);
      expect(find.text('Posted.'), findsOneWidget);
      expect(find.text('Tomatoes are in'), findsOneWidget);
      expect(find.text("Show what's new"), findsNothing);
    });

    testWidgets('says that a post from there is not in it if she left '
        'meanwhile', (tester) async {
      app.destinations = [
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      await open(tester);
      await send(tester, 'Tomatoes are in');
      app.sending.add(out('tomatoes'));
      await tester.pumpAndSettle();
      expect(
        find.text('Posted. ${leftOutWords(['Gardeners'])}'),
        findsOneWidget,
      );
    });

    testWidgets('says where a post from there waits', (tester) async {
      app.destinations = [
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      await open(tester);
      await send(tester, 'Tomatoes are in');
      app
        ..places = [stands(PostInState.waiting, why: PostWaitsFor.anotherNode)]
        ..sending.add(out('tomatoes'));
      await tester.pumpAndSettle();
      expect(
        find.text(
          'Posted. Waiting for another node of Gardeners. Your node posts it '
          'there then.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('says why not where she cannot', (tester) async {
      app.destinations = [to('Gardeners', may: CommunityMayPost.needsSponsor)];
      await open(tester);
      expect(
        find.text('${mayPostWords(CommunityMayPost.needsSponsor)}.'),
        findsOneWidget,
      );
      expect(find.byType(ComposeScreen), findsNothing);
    });

    testWidgets('says so where her node is still checking it', (tester) async {
      app.destinations = [to('Birds')];
      await open(tester);
      expect(
        find.text('Your node is still checking this community.'),
        findsOneWidget,
      );
    });

    testWidgets('has the button off while her node is away', (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          home: CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
        ),
      );
      node
        ..reachability = Reachability.offline
        ..networkChangedForTests(const []);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<FloatingActionButton>(find.byType(FloatingActionButton))
            .onPressed,
        null,
      );
    });
  });

  group('under her own post', () {
    Post mine({String author = 'Kim', String? deletable = 'tomatoes'}) => Post(
      regions: const [],
      id: 'tomatoes',
      author: author,
      authorIdentity: 'id-$author',
      published: '2026-12-01T00:00:00Z',
      text: 'Tomatoes are in',
      media: const [],
      resharerHosts: false,
      liked: false,
      opened: false,
      deletable: deletable,
      places: app.places,
    );

    Future<void> card(WidgetTester tester, [Post? post]) async {
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ListView(
              children: [PostCard(node: node, post: post ?? mine())],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    Future<void> choose(WidgetTester tester, String action) async {
      await tester.tap(find.byTooltip('Your post in Gardeners'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    testWidgets('each community has its line', (tester) async {
      final soon = DateTime.now().add(const Duration(days: 9));
      final lines = {
        stands(PostInState.waiting, why: PostWaitsFor.anotherNode):
            'Waiting for another node of Gardeners. Your node posts it there '
            'then.',
        stands(PostInState.waiting, why: PostWaitsFor.nextRound):
            'On its way to Gardeners',
        stands(PostInState.waiting, why: PostWaitsFor.paused):
            'Gardeners is paused. Your node posts it there once you resume '
            'it.',
        stands(PostInState.waiting, why: PostWaitsFor.settling):
            'Your node is checking what you can do in Gardeners. It posts it '
            'there if you may.',
        stands(PostInState.waiting, why: PostWaitsFor.sponsor):
            'It needs a sponsor in Gardeners.',
        stands(PostInState.waiting, why: PostWaitsFor.room):
            'Your node has no room for your own post in Gardeners. You can '
            'give this community more.',
        stands(PostInState.unconfirmed): 'In Gardeners, not confirmed yet',
        stands(PostInState.confirmed): 'In Gardeners',
        stands(PostInState.tooFew, until: soon.millisecondsSinceEpoch):
            "Not confirmed in Gardeners: too few members' nodes saw it in its "
            "first day. It's shown there until",
        stands(PostInState.tooFew, until: start):
            "Not confirmed in Gardeners: too few members' nodes saw it in its "
            "first day. It isn't shown there any more.",
        stands(PostInState.takenOut): 'Taken out of Gardeners',
      };
      for (final MapEntry(key: p, value: words) in lines.entries) {
        app.places = [p];
        await card(tester);
        expect(find.textContaining(words), findsOneWidget, reason: words);
        expectPlainWords(tester);
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('one waiting can be held back', (tester) async {
      app.places = [stands(PostInState.waiting, why: PostWaitsFor.anotherNode)];
      await card(tester);
      await choose(tester, "Don't post it there");
      expect(app.asked, ["don't place gardeners"]);
      expect(find.textContaining('Gardeners'), findsNothing);
    });

    testWidgets('one her node placed meanwhile cannot, and she is told', (
      tester,
    ) async {
      app
        ..places = [stands(PostInState.waiting, why: PostWaitsFor.nextRound)]
        ..signedMeanwhile = true;
      await card(tester);
      await choose(tester, "Don't post it there");
      expect(find.text(tooLateWords('Gardeners')), findsOneWidget);
      expect(find.text('In Gardeners, not confirmed yet'), findsOneWidget);
    });

    testWidgets('one that is there is taken out once she says so, and can be '
        'put back', (tester) async {
      app
        ..destinations = [to('Gardeners')]
        ..places = [stands(PostInState.confirmed)];
      await card(tester);
      await choose(tester, 'Take it out');
      expect(find.text(takeOutWords('Gardeners')), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(app.asked, isEmpty);
      await choose(tester, 'Take it out');
      await tester.tap(find.widgetWithText(FilledButton, 'Take it out'));
      await tester.pumpAndSettle();
      expect(app.asked, ['take out gardeners']);
      expect(find.text('Taken out of Gardeners'), findsOneWidget);
      await choose(tester, 'Put it back');
      expect(app.asked.last, 'place gardeners');
      expect(find.textContaining('Waiting for another node'), findsOneWidget);
    });

    testWidgets('what her node refuses is said, and the line stays', (
      tester,
    ) async {
      app
        ..places = [stands(PostInState.tooFew, until: start)]
        ..refuses = Exception('that post is already placed there');
      await card(tester);
      await choose(tester, 'Post it there again');
      expect(find.textContaining('already placed there'), findsOneWidget);
      expect(find.textContaining('Not confirmed in Gardeners'), findsOneWidget);
    });

    testWidgets('what was done is not said to have failed when only the '
        'answer got lost', (tester) async {
      // She had taken it out, asked for it back, and takes that back.
      app
        ..places = [stands(PostInState.waiting, why: PostWaitsFor.nextRound)]
        ..wasTakenOut = true
        ..answerLost = true;
      await card(tester);
      await choose(tester, "Don't post it there");
      expect(find.text('Taken out of Gardeners'), findsOneWidget);
      expect(find.byType(SnackBar), findsNothing);
      await choose(tester, 'Put it back');
      expect(find.textContaining('Waiting for another node'), findsOneWidget);
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets('with the Front Page switched off there is nothing of them', (
      tester,
    ) async {
      app.places = [stands(PostInState.confirmed)];
      node.frontPage = false;
      await card(tester);
      expect(find.text('In Gardeners'), findsNothing);
      await tester.tap(find.byTooltip('More'));
      await tester.pumpAndSettle();
      expect(find.text('Delete'), findsOneWidget);
      expect(find.text('Post in a community'), findsNothing);
    });

    testWidgets('one on its way gets there without her asking', (tester) async {
      app.places = [stands(PostInState.waiting, why: PostWaitsFor.nextRound)];
      await card(tester);
      expect(find.text('On its way to Gardeners'), findsOneWidget);
      app.places = [stands(PostInState.unconfirmed)];
      await tester.pump(const Duration(seconds: 16));
      await tester.pumpAndSettle();
      expect(find.text('In Gardeners, not confirmed yet'), findsOneWidget);
    });

    testWidgets('a list read later says best where it stands', (tester) async {
      app.places = [stands(PostInState.unconfirmed)];
      final post = mine();
      await node.readPlaces('tomatoes');
      app.places = [stands(PostInState.confirmed)];
      node.readNow([mine()]);
      await card(tester, post);
      expect(find.text('In Gardeners'), findsOneWidget);
    });

    testWidgets('one she has already goes to a community from its menu', (
      tester,
    ) async {
      app.destinations = [
        to('Birds'),
        to('Gardeners', profile: CommunityShowsProfile.posted),
      ];
      app.places = [stands(PostInState.confirmed, name: 'Birds')];
      await card(tester);
      await tester.tap(find.byTooltip('More'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Post in a community'));
      await tester.pumpAndSettle();
      expect(
        tester.widget<ListTile>(find.widgetWithText(ListTile, 'Birds')).enabled,
        false,
        reason: "it's there",
      );
      await tester.tap(find.widgetWithText(ListTile, 'Gardeners'));
      await tester.pumpAndSettle();
      expect(app.asked, ['place gardeners']);
      expect(
        find.textContaining('Waiting for another node of Gardeners'),
        findsOneWidget,
      );
    });

    testWidgets("somebody else's has neither", (tester) async {
      await card(tester, mine(author: 'Alice', deletable: null));
      await tester.tap(find.byTooltip('More'));
      await tester.pumpAndSettle();
      expect(find.text('Post in a community'), findsNothing);
    });

    testWidgets('deleting it says it goes from its communities too', (
      tester,
    ) async {
      app.places = [
        stands(PostInState.confirmed),
        stands(PostInState.unconfirmed, name: 'Birds'),
        stands(PostInState.takenOut, name: 'Clouds'),
        stands(PostInState.confirmed, name: 'Rivers', paused: true),
        stands(
          PostInState.waiting,
          name: 'Stars',
          why: PostWaitsFor.anotherNode,
        ),
        stands(PostInState.tooFew, name: 'Trees', until: start),
      ];
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await card(tester);
      // The card's date is too wide at this size in the tests' font, whose
      // letters are as wide as they're high. This is about the sheet.
      tester.takeException();
      await tester.tap(find.byTooltip('More'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining(
          'It goes from Gardeners and Birds too. Rivers is paused: it goes '
          'from there once you resume it. What people said there stays. It '
          "isn't posted in Stars then.",
        ),
        findsOneWidget,
      );
      expect(tester.takeException(), null, reason: 'large letters fit');
    });
  });
}
