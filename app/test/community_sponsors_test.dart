import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/format.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/ask_sponsor_screen.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/screens/sponsoring_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';
import 'package:osp_app/widgets/post_card.dart';
import 'package:osp_app/widgets/where_to_post.dart';

import 'community_fixture.dart';
import 'plain_words.dart';

/// Her node, as far as sponsors go (Doc 46, R5).
class SponsorsNode extends FakeApp {
  final asked = <String>[];
  Object? refuses;

  List<PossibleSponsor> possible = const [
    PossibleSponsor(identity: 'id-Bob', name: 'Bob', followed: true),
    PossibleSponsor(identity: 'id-Alice', name: 'Alice', followed: false),
  ];
  SponsorAskState comes = SponsorAskState.asked;
  List<PostInCommunity> places = [];
  CommunityShowsProfile shown = CommunityShowsProfile.yes;

  List<SponsorRequest> requests = [];
  SponsorOutcome outcome = const SponsorOutcome(came: SponsorCame.sponsored);
  List<SponsorshipGiven> given = [];
  int? againMs;

  void _does(String what) {
    asked.add(what);
    if (refuses case final e?) throw e;
  }

  @override
  Future<List<PossibleSponsor>> communitySponsors({required String id}) async =>
      possible;

  @override
  Future<SponsorAsk> communityAskSponsor({
    required String id,
    required String post,
    required String sponsor,
    required String note,
  }) async {
    _does('ask $sponsor about $post in $id: $note');
    return ask(
      comes,
      who: possible.firstWhere((p) => p.identity == sponsor).name,
    );
  }

  @override
  Future<void> communityAskSponsorBack({
    required String id,
    required String post,
  }) async {
    _does('back $id');
    places = [];
  }

  @override
  Future<void> communityPlace({
    required String id,
    required String post,
  }) async {
    _does('place $id');
    places = [stands(PostInState.waiting, why: PostWaitsFor.nextRound)];
  }

  @override
  Future<List<PostInCommunity>> postPlaces({required String post}) async =>
      places;

  @override
  Future<List<CommunityDestination>> communityDestinations({
    String? post,
  }) async => [
    CommunityDestination(
      id: 'gardeners',
      name: 'Gardeners',
      may: CommunityMayPost.needsSponsor,
      profile: shown,
    ),
    CommunityDestination(
      id: 'birds',
      name: 'Birds',
      may: CommunityMayPost.yes,
      profile: shown,
    ),
  ];

  @override
  Future<List<SponsorRequest>> sponsorRequests() async => requests;

  @override
  Future<SponsorOutcome> sponsorPost({
    required String id,
    required String post,
  }) async {
    _does('sponsor $post in $id');
    requests = [];
    return outcome;
  }

  @override
  Future<void> declineSponsoring({
    required String id,
    required String post,
  }) async {
    _does('decline $post in $id');
    requests = [];
  }

  @override
  Future<SponsorshipsGiven> communitySponsorships({required String id}) async =>
      SponsorshipsGiven(given: given, againMs: againMs);

  @override
  Future<void> withdrawSponsorship({
    required String id,
    required String sponsorship,
  }) async {
    _does('withdraw $sponsorship');
    given = [
      for (final s in given)
        s.id == sponsorship ? sponsored(SponsorshipState.withdrawn) : s,
    ];
  }
}

SponsorAsk ask(SponsorAskState state, {String who = 'Bob'}) => SponsorAsk(
  sponsorIdentity: 'id-$who',
  sponsor: who,
  askedMs: start,
  state: state,
);

PostInCommunity stands(
  PostInState state, {
  PostWaitsFor? why,
  SponsorAsk? ask,
  String? sponsoredBy,
}) => PostInCommunity(
  id: 'gardeners',
  name: 'Gardeners',
  state: state,
  why: why,
  paused: false,
  ask: ask,
  sponsoredBy: sponsoredBy,
);

SponsorRequest kimAsks({int files = 0, int? againMs, String note = ''}) =>
    SponsorRequest(
      community: 'gardeners',
      communityName: 'Gardeners',
      authorIdentity: 'id-Kim',
      author: 'Kim',
      post: 'tomatoes',
      text: 'Tomatoes are in',
      files: files,
      code: 'osp:post/tomatoes?by=OSP1KIM',
      note: note,
      askedMs: start,
      againMs: againMs,
    );

SponsorshipGiven sponsored(SponsorshipState state) => SponsorshipGiven(
  id: 's1',
  post: 'tomatoes',
  authorIdentity: 'id-Kim',
  author: 'Kim',
  givenMs: start,
  state: state,
);

void main() {
  late Directory root;
  late SponsorsNode app;
  late HomeNode node;

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_sponsors_test');
    app = SponsorsNode();
    node =
        HomeNode.forTests(
            app,
            UploadsFolder(
              Directory('${root.path}/uploads'),
              pickerDir: Directory('${root.path}/cache'),
            ),
          )
          ..paired = const NodeInfo(name: 'Kim', identity: 'id-Kim', paired: '')
          ..reachability = Reachability.online
          ..frontPage = true;
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  Post mine() => Post(
    regions: const [],
    id: 'tomatoes',
    author: 'Kim',
    authorIdentity: 'id-Kim',
    published: '2026-12-01T00:00:00Z',
    text: 'Tomatoes are in',
    media: const [],
    resharerHosts: false,
    liked: false,
    opened: false,
    deletable: 'tomatoes',
    places: app.places,
  );

  Future<void> show(WidgetTester tester, Widget screen) async {
    phoneSized(tester);
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pumpAndSettle();
  }

  Future<void> card(WidgetTester tester) async {
    // As her node says it stands now.
    await node.readPlaces('tomatoes');
    await show(
      tester,
      Scaffold(
        body: ListView(
          children: [PostCard(key: UniqueKey(), node: node, post: mine())],
        ),
      ),
    );
  }

  Future<void> choose(WidgetTester tester, String action) async {
    await tester.tap(find.byTooltip('Your post in Gardeners'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(action));
    await tester.pumpAndSettle();
  }

  testWidgets('she asks one person from the menu of her post', (tester) async {
    await card(tester);
    await tester.tap(find.byTooltip('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Post in a community'));
    await tester.pumpAndSettle();
    // After the one she can post in herself.
    final names = tester
        .widgetList<ListTile>(
          find.descendant(
            of: find.byType(BottomSheet),
            matching: find.byType(ListTile),
          ),
        )
        .map((t) => (t.title! as Text).data)
        .toList();
    expect(names, ['Birds', 'Gardeners']);
    await tester.tap(find.text('Gardeners'));
    await tester.pumpAndSettle();
    expect(find.byType(AskSponsorScreen), findsOneWidget);
    expect(find.text(needsSponsorWords('Gardeners')), findsOneWidget);
    expect(find.text('You follow them'), findsOneWidget);
    // Nobody is chosen for her, and nothing said of somebody unnamed.
    final button = find.widgetWithText(FilledButton, 'Ask');
    expect(tester.widget<FilledButton>(button).onPressed, null);

    await tester.tap(find.text('Bob'));
    await tester.pumpAndSettle();
    expect(find.text(askingTellsWords('Bob')), findsOneWidget);
    expectPlainWords(tester);
    await tester.enterText(find.byType(TextField), 'Could you look? ');
    app.places = [
      stands(
        PostInState.waiting,
        why: PostWaitsFor.sponsor,
        ask: ask(SponsorAskState.asked),
      ),
    ];
    await tester.tap(find.text('Ask Bob'));
    await tester.pumpAndSettle();
    expect(app.asked, [
      'ask id-Bob about tomatoes in gardeners: Could you look?',
    ]);
    expect(find.byType(AskSponsorScreen), findsNothing);
    expect(
      find.text(askedNowWords(ask(SponsorAskState.asked), 'Gardeners')),
      findsOneWidget,
    );
    expect(
      find.text(askWords(ask(SponsorAskState.asked), 'Gardeners')),
      findsOneWidget,
    );
  });

  testWidgets('a new post can be given to nobody yet', (tester) async {
    await show(
      tester,
      Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => pickCommunity(context, node),
            child: const Text('add'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('add'));
    await tester.pumpAndSettle();
    final tile = tester.widget<ListTile>(
      find.widgetWithText(ListTile, 'Gardeners'),
    );
    expect(tile.enabled, false);
    expect(
      find.text('Needs a sponsor. You can ask for one once your post is out'),
      findsOneWidget,
    );
  });

  testWidgets('what goes wrong as she asks is said, and she can try again', (
    tester,
  ) async {
    Future<void> screen() => show(
      tester,
      AskSponsorScreen(
        key: UniqueKey(),
        node: node,
        community: 'gardeners',
        name: 'Gardeners',
        post: mine(),
      ),
    );
    app.refuses = Exception('no node is known for them');
    await screen();
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Ask Alice'));
    await tester.tap(find.text('Ask Alice'));
    await tester.pumpAndSettle();
    expect(find.textContaining("Couldn't ask Alice"), findsOneWidget);
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Ask Alice'))
          .onPressed,
      isNotNull,
    );
    app.possible = const [];
    await screen();
    expect(find.text(nobodyToAskWords('Gardeners')), findsOneWidget);
    expectPlainWords(tester);
  });

  testWidgets('the line under her post says how it stands', (tester) async {
    final said = <SponsorAskState, String>{
      SponsorAskState.onItsWay:
          "Asking Bob to sponsor it in Gardeners. Their node hasn't answered "
          'yet.',
      SponsorAskState.asked:
          'Asked Bob on ${formatDate(at(start))} to sponsor it in Gardeners.',
      SponsorAskState.no: "Bob didn't take it on in Gardeners.",
      SponsorAskState.cant: "Bob can't sponsor a post in Gardeners.",
      SponsorAskState.oneOpen:
          'Bob has another request of yours in Gardeners, and takes one at a '
          'time.',
      SponsorAskState.outOfTime:
          'No answer from Bob in 14 days, about '
          'Gardeners.',
    };
    for (final MapEntry(key: state, value: words) in said.entries) {
      final open =
          state == SponsorAskState.onItsWay || state == SponsorAskState.asked;
      app.places = [
        open
            ? stands(
                PostInState.waiting,
                why: PostWaitsFor.sponsor,
                ask: ask(state),
              )
            : stands(PostInState.notThere, ask: ask(state)),
      ];
      await card(tester);
      expect(find.text(words), findsOneWidget, reason: '$state');
      await tester.tap(find.byTooltip('Your post in Gardeners'));
      await tester.pumpAndSettle();
      expect(
        find.text(open ? 'Take the request back' : 'Ask somebody else'),
        findsOneWidget,
      );
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();
      expectPlainWords(tester);
    }
    // Once it's there, with whom it's there by.
    app.places = [
      stands(PostInState.confirmed, ask: ask(SponsorAskState.sponsored)),
    ];
    await card(tester);
    expect(find.text('In Gardeners. Bob sponsored it'), findsOneWidget);
  });

  testWidgets('she takes a request back, or asks somebody else', (
    tester,
  ) async {
    app.places = [
      stands(
        PostInState.waiting,
        why: PostWaitsFor.sponsor,
        ask: ask(SponsorAskState.asked),
      ),
    ];
    await card(tester);
    await choose(tester, 'Take the request back');
    expect(app.asked, ['back gardeners']);
    expect(find.textContaining('Asked Bob'), findsNothing);

    app
      ..asked.clear()
      ..places = [stands(PostInState.notThere, ask: ask(SponsorAskState.no))];
    await card(tester);
    await choose(tester, 'Ask somebody else');
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Ask Alice'));
    await tester.tap(find.text('Ask Alice'));
    await tester.pumpAndSettle();
    expect(app.asked, ['ask id-Alice about tomatoes in gardeners: ']);
  });

  testWidgets('one sponsored without her asking goes there once she says so', (
    tester,
  ) async {
    app
      ..shown = CommunityShowsProfile.notAsked
      ..places = [stands(PostInState.notThere, sponsoredBy: 'Bob')];
    await card(tester);
    expect(
      find.text('Bob sponsored your post. Post it in Gardeners?'),
      findsOneWidget,
    );
    expect(app.asked, isEmpty);
    // Her first post there: she reads what goes along.
    await choose(tester, 'Post it there');
    expect(find.text(profileGoesWords), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(app.asked, isEmpty);
    await choose(tester, 'Post it there');
    await tester.tap(find.text('Add it'));
    await tester.pumpAndSettle();
    expect(app.asked, ['place gardeners']);
    expect(find.text('On its way to Gardeners'), findsOneWidget);
  });

  group('asked of her', () {
    testWidgets('it shows on the Front Page, and leads to the post', (
      tester,
    ) async {
      Future<void> frontPage() => show(
        tester,
        Builder(
          builder: (context) => Scaffold(
            body: FrontPageTab(
              key: UniqueKey(),
              node: node,
              open: (screen) => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => screen),
              ),
            ),
          ),
        ),
      );
      await frontPage();
      expect(find.byIcon(Icons.how_to_reg_outlined), findsNothing);
      app.requests = [kimAsks(note: 'Could you have a look?', files: 2)];
      await frontPage();
      await tester.tap(find.text('1 post to sponsor'));
      await tester.pumpAndSettle();
      expect(find.byType(SponsorRequestsScreen), findsOneWidget);
      expect(
        find.text('Kim asks you to sponsor a post in Gardeners'),
        findsOneWidget,
      );
      expect(find.text('“Could you have a look?”'), findsOneWidget);
      expect(find.text('Tomatoes are in'), findsOneWidget);
      expect(
        find.text('See the post, with 2 photos or videos'),
        findsOneWidget,
      );
      expectPlainWords(tester);
    });

    testWidgets('she sponsors it once she has read that it is public', (
      tester,
    ) async {
      app.requests = [kimAsks()];
      await show(tester, SponsorRequestsScreen(node: node));
      await tester.tap(find.text('Sponsor it'));
      await tester.pumpAndSettle();
      expect(
        find.text(sponsoringIsPublicWords('Gardeners', 'Kim')),
        findsOneWidget,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(app.asked, isEmpty);
      await tester.tap(find.text('Sponsor it'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text('Sponsor it'),
        ),
      );
      await tester.pumpAndSettle();
      expect(app.asked, ['sponsor tomatoes in gardeners']);
      expect(find.textContaining('You sponsored it'), findsOneWidget);
      expect(
        find.text('Nobody asks you to sponsor a post now.'),
        findsOneWidget,
      );
    });

    testWidgets('she says no, and is told what that tells', (tester) async {
      app.requests = [kimAsks()];
      await show(tester, SponsorRequestsScreen(node: node));
      await tester.tap(find.text('Not this one'));
      await tester.pumpAndSettle();
      expect(app.asked, ['decline tomatoes in gardeners']);
      expect(
        find.text("Kim is told that you didn't take it on."),
        findsOneWidget,
      );
    });

    testWidgets('at her limit she reads when she can again', (tester) async {
      final again = start + const Duration(days: 9).inMilliseconds;
      app.requests = [kimAsks(againMs: again)];
      await show(tester, SponsorRequestsScreen(node: node));
      expect(find.text(sponsorAgainWords('Gardeners', again)), findsOneWidget);
      Finder button(String text) => find.ancestor(
        of: find.text(text),
        matching: find.bySubtype<ButtonStyleButton>(),
      );
      bool enabled(String text) =>
          tester.widget<ButtonStyleButton>(button(text)).enabled;
      expect(enabled('Sponsor it'), false);
      expect(enabled('Not this one'), true);
      // Each way it can end has words.
      for (final came in SponsorCame.values) {
        for (final ms in [null, again]) {
          final words = sponsorOutcomeWords(
            SponsorOutcome(came: came, againMs: ms),
            kimAsks(),
          );
          expect(words, isNot(contains('null')));
        }
      }
    });
  });

  testWidgets('what she sponsored is on the community page, to be withdrawn', (
    tester,
  ) async {
    Future<void> about() async {
      await show(
        tester,
        CommunityScreen(
          key: UniqueKey(),
          node: node,
          id: 'gardeners',
          name: 'Gardeners',
        ),
      );
      await tester.tap(find.text('About'));
      await tester.pumpAndSettle();
    }

    await about();
    expect(find.text('What you sponsored'), findsNothing);
    app.given = [sponsored(SponsorshipState.open)];
    await about();
    await tester.tap(find.text('What you sponsored'));
    await tester.pumpAndSettle();
    expect(find.text('A post by Kim'), findsOneWidget);
    final until = at(start).add(const Duration(days: 14));
    expect(
      find.text('Not posted yet. It can be until ${formatDate(until)}.'),
      findsOneWidget,
    );
    expectPlainWords(tester);
    await tester.tap(find.text('Withdraw'));
    await tester.pumpAndSettle();
    expect(find.text(withdrawSponsorshipWords('Kim')), findsOneWidget);
    await tester.tap(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.text('Withdraw'),
      ),
    );
    await tester.pumpAndSettle();
    expect(app.asked, ['withdraw s1']);
    expect(find.text('You withdrew it'), findsOneWidget);
    expect(find.text('Withdraw'), findsNothing);
  });

  testWidgets('everything fits with large letters', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    app
      ..requests = [
        kimAsks(
          note: 'Could you have a look at this one, please? ' * 4,
          files: 3,
          againMs: start,
        ),
      ]
      ..given = [sponsored(SponsorshipState.open)];
    for (final screen in [
      AskSponsorScreen(
        node: node,
        community: 'gardeners',
        name: 'Gardeners',
        post: mine(),
      ),
      SponsorRequestsScreen(node: node),
      SponsorshipsScreen(node: node, community: 'gardeners', name: 'Gardeners'),
    ]) {
      await show(tester, screen);
      expect(tester.takeException(), isNull, reason: '$screen');
      await tester.drag(find.byType(ListView).first, const Offset(0, -2000));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: '$screen');
    }
  });
}
