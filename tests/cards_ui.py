"""어느 카드를 보여 줄지의 시험: 누르려는 순간에는 바꾸지 않기, 뒤에서 끝난 작업 알리기, 새로 재생한 것 따라가기, 작업 카드의 글자와 끄기 버튼."""
from _browser import main
from idle_ui import Idle
from list_ui import SPOTIFY, YOUTUBE

COPY = {"key": "copy", "app": "explorer.exe", "name": "파일 탐색기 - 실행 중인 창 1개", "value": .2, "browser": False,
        "info": {"title": "4개 항목 복사 중", "item": "a.bin", "itemPath": "", "from": "A", "to": "B", "remaining": "4개(28GB)", "timeLeft": "약 20초 남음",
                 "speed": "", "win": 5, "token": "1:eltTile", "paused": False, "canPause": True, "canCancel": True}}
PAUSED = dict(SPOTIFY, playing=False)
SONG, VIDEO, COPYING = "밤 산책", "겨울 숲", "4개 항목 복사 중"


def job(app="C:\\x\\Setup.exe", value=.3, browser=False):
    return dict(key=app, app=app, name="작업기 - 실행 중인 창 1개", value=value, browser=browser, info=None)


class Cards(Idle):
    def now(self):
        """상태창이 멈춘 뒤에 보이는 카드의 제목"""
        self.pill.wait_for_function("document.querySelectorAll('.layer:not(.off)').length === 1", timeout=4000)
        return self.pill.evaluate("document.querySelector('.layer:not(.off) .t1').textContent")

    def in_panel(self):
        self.settle(700)
        return self.panel.evaluate("[...document.querySelectorAll('.pl:not(.off)')].map(e => (e.querySelector('.m-title') || e.querySelector('.f-sub')).textContent)")

    def flashed(self):
        """테두리가 반짝였는지. 물어보면 지운다."""
        return self.pill.evaluate("(p => { const on = p.classList.contains('arrive'); p.classList.remove('arrive'); return on; })(document.querySelector('#pill'))")

    def marked(self):
        return self.pill.locator(".seg-i.new").count()


def test_card_stays_under_the_mouse(browser):
    for mode in "ABC":
        w = Cards(browser, mode=mode)
        w.media(SPOTIFY)
        w.wait_card(SONG)
        x = w.pill.locator(".layer:not(.off) [data-a=next]").bounding_box()["x"] + 14
        w.input("move", x)
        w.fire(w.pill, "jobs", [COPY])
        assert w.flashed() and w.marked() == 1
        w.pill.wait_for_timeout(400)
        w.input("click", x)
        w.settle()
        assert not w.calls("copy_cmd") and [c["action"] for c in w.calls("media_cmd")] == ["next"]
        # 마우스를 치운 뒤에도 뒤늦게 넘어가지 않는다
        w.input("leave")
        w.pill.wait_for_timeout(1500)
        assert w.now() == SONG and w.marked() == 1
        assert not w.errors, w.errors


def test_open_panel_keeps_its_card(browser):
    w = Cards(browser)
    w.media(SPOTIFY)
    w.wait_card(SONG)
    w.input("move")
    w.input("click")
    w.settle(400)
    w.input("leave")
    w.fire(w.pill, "jobs", [COPY])
    assert w.flashed() and w.in_panel() == [SONG]
    assert w.panel.locator("#panel-dots .new").count() == 1
    assert not w.errors, w.errors


def test_new_job_still_shows_when_nobody_is_pointing(browser):
    w = Cards(browser)
    w.media(SPOTIFY)
    w.wait_card(SONG)
    w.fire(w.pill, "jobs", [COPY])
    w.pill.wait_for_timeout(700)
    assert w.now() == COPYING
    w.pill.wait_for_timeout(1700)
    assert w.now() == SONG
    assert not w.errors, w.errors


def test_finished_out_of_sight(browser):
    w = Cards(browser, mode="B")
    w.media(SPOTIFY)
    w.wait_card(SONG)
    w.fire(w.pill, "jobs", [COPY])
    w.input("wheel", 20, 100)
    w.pill.wait_for_timeout(500)
    w.input("wheel", 20, -100)      # 한 번 봤으니 파란 표시는 없다
    w.input("leave")
    w.pill.wait_for_timeout(500)
    assert w.now() == SONG and w.marked() == 0
    w.flashed()
    w.fire(w.pill, "jobs", [dict(COPY, value=1)])
    w.fire(w.pill, "jobs", [])
    assert w.flashed() and w.marked() == 1 and w.now() == SONG
    # 보고 있던 작업이 끝날 때는 완료 표시로 충분하다
    w = Cards(browser)
    w.fire(w.pill, "jobs", [COPY])
    w.wait_card(COPYING)
    w.fire(w.pill, "jobs", [dict(COPY, value=1)])
    w.fire(w.pill, "jobs", [])
    assert not w.flashed() and w.marked() == 0
    assert not w.errors, w.errors


def test_follows_what_starts_playing(browser):
    w = Cards(browser)
    w.media(SPOTIFY, dict(YOUTUBE, playing=False))
    w.wait_card(SONG)
    # 둘 다 재생 중이면 보던 것을 그대로 둔다
    w.media(SPOTIFY, YOUTUBE)
    w.pill.wait_for_timeout(600)
    assert w.now() == SONG
    w.media(PAUSED, dict(YOUTUBE, playing=False))
    w.pill.wait_for_timeout(3200)
    assert w.now() == SONG
    w.media(PAUSED, YOUTUBE)
    w.pill.wait_for_timeout(700)
    assert w.now() == VIDEO
    assert not w.errors, w.errors


def test_follows_a_new_player(browser):
    w = Cards(browser)
    w.media(PAUSED)
    w.wait_card(SONG)
    w.media(PAUSED, YOUTUBE)
    w.pill.wait_for_timeout(700)
    assert w.now() == VIDEO
    assert not w.errors, w.errors


def test_does_not_follow(browser):
    # 메뉴에서 ‘화면 그대로 두기’를 골랐다
    w = Cards(browser, mode="B")
    w.media(PAUSED)
    w.wait_card(SONG)
    w.media(PAUSED, YOUTUBE)
    w.pill.wait_for_timeout(700)
    assert w.now() == SONG
    # 마우스가 올라가 있으면 치운 뒤에, 그사이 직접 고르면 고른 것을 그대로
    for picks in (False, True):
        w = Cards(browser)
        w.media(PAUSED)
        w.wait_card(SONG)
        w.input("move", 200)
        w.media(PAUSED, YOUTUBE)
        w.pill.wait_for_timeout(700)
        assert w.now() == SONG
        if picks:
            w.input("wheel", 20, -100)
            w.pill.wait_for_timeout(300)
            w.input("wheel", 20, 100)
        w.input("leave")
        w.pill.wait_for_timeout(1700)
        assert w.now() == (SONG if picks else VIDEO)
    # 다음 곡으로 넘어가며 잠깐 멈췄다 이어지는 것은 새로 재생한 것이 아니다
    w = Cards(browser)
    w.media(YOUTUBE, PAUSED)
    w.pill.wait_for_timeout(700)
    w.input("wheel", 20, 100)
    w.input("wheel", 20, 100)
    w.pill.wait_for_timeout(500)
    w.input("leave")
    assert w.now() == SONG
    w.media(dict(YOUTUBE, playing=False), PAUSED)
    w.pill.wait_for_timeout(800)
    w.media(YOUTUBE, PAUSED)
    w.pill.wait_for_timeout(1500)
    assert w.now() == SONG
    assert not w.errors, w.errors


def test_unknown_progress(browser):
    for value in (0, None):
        w = Cards(browser)
        w.fire(w.pill, "jobs", [job(value=value)])
        w.wait_card("작업기")
        assert w.pill.locator(".layer .t2").inner_text() == "진행 중", value
        w.input("click")
        w.settle(500)
        assert w.panel.locator(".num").inner_text() == "—" and w.panel.locator(".unit").is_hidden()
        w.fire(w.pill, "jobs", [job(value=.42)])
        w.settle()
        assert w.pill.locator(".layer .t2").inner_text() == "42%" and w.panel.locator(".num").inner_text() == "42"
        assert w.panel.locator(".unit").is_visible()
    # 복사 창은 진행률을 안다. 처음의 0%는 진짜 0%다.
    w = Cards(browser)
    w.fire(w.pill, "jobs", [dict(COPY, value=0)])
    w.wait_card(COPYING)
    assert w.pill.locator(".layer .t2").inner_text() == "0%, 약 20초 남음"
    assert not w.errors, w.errors


def test_quit_button_by_program(browser):
    programs = [("C:\\x\\Operation.exe", 1), ("C:\\x\\Zenith.exe", 1), ("C:\\x\\Setup.exe", 1), ("C:\\Chrome\\Backup.exe", 1),
                ("explorer.exe", 0), ("C:\\x\\zen.exe", 0), ("Chrome", 0), ("MSEdge", 0), ("Chrome.UserData.Default", 0), ("Mozilla.Firefox_n80bbvh6b1yt2!App", 0)]
    for app, quits in programs:
        w = Cards(browser)
        w.fire(w.pill, "jobs", [job(app)])
        w.wait_card("작업기")
        w.input("click")
        w.settle(400)
        assert w.panel.locator("#panel [data-a=quit]").count() == quits, app
        assert not w.errors, w.errors
    # 앱이 브라우저라고 알려 주면 이름을 몰라도 끄지 않는다 (Firefox의 ID는 설치 위치로 만든 숫자다)
    w = Cards(browser)
    w.fire(w.pill, "jobs", [job("308046B0AF4A39CB", browser=True)])
    w.wait_card("작업기")
    w.input("click")
    w.settle(400)
    assert w.panel.locator("#panel [data-a=quit]").count() == 0


def test_names_of_programs(browser):
    w = Cards(browser)
    names = {"C:\\x\\Knowledge.exe": "Knowledge", "C:\\x\\ChromeCleaner.exe": "ChromeCleaner", "Chrome": "Chrome", "MSEdge": "Edge", "msedge.exe": "Edge",
             "C:\\x\\firefox.exe": "Firefox", "Spotify.exe": "Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify": "Spotify",
             "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic": "미디어 플레이어", "18496Starpine.Screenbox_rm8wvch11q4my!App": "Screenbox"}
    for app, name in names.items():
        w.media()
        w.pill.wait_for_timeout(100)
        w.media(dict(PAUSED, id=app + "#0", app=app, name=None, artist=""))
        w.pill.wait_for_function("n => document.querySelector('.layer:last-child .t2')?.textContent === n", arg=name, timeout=2000)
    assert not w.errors, w.errors


def end(w, **more):
    """복사가 100%를 찍고 끝난다"""
    w.fire(w.pill, "jobs", [dict(COPY, value=1, **more)])
    w.fire(w.pill, "jobs", [])


def test_finished_card_waits_for_the_mouse(browser):
    """끝난 카드를 가리키고 있으면 치우지 않는다. 닫기를 누르려는 순간에 뒤의 음악 카드로 바뀌면 ‘다음 곡’이 눌린다."""
    for mode in "ABC":
        w = Cards(browser, mode=mode)
        w.media(SPOTIFY)
        w.wait_card(SONG)
        w.fire(w.pill, "jobs", [COPY])
        if mode == "B":
            w.input("wheel", 20, 100)
        w.pill.wait_for_timeout(600)
        assert w.now() == COPYING, mode
        x = w.pill.locator(".layer:not(.off) [data-a=cancel]").bounding_box()["x"] + 14
        w.input("move", x)
        end(w)
        w.pill.wait_for_timeout(7000 if mode != "A" else 3500)
        assert w.now().startswith("4개 항목 복사"), mode
        # 마우스를 치우면 조금 뒤에 정리된다
        w.input("leave")
        w.pill.wait_for_timeout(2500)
        assert w.now() == SONG and w.pill.locator(".layer").count() == 1, mode
        assert not w.errors, w.errors


def test_returns_after_the_job_is_done(browser):
    w = Cards(browser, mode="A")
    w.media(SPOTIFY)
    w.wait_card(SONG)
    w.fire(w.pill, "jobs", [COPY])
    w.pill.wait_for_timeout(2500)
    assert w.now() == COPYING                    # 끝날 때까지 보여 준다
    end(w)
    w.pill.wait_for_timeout(900)
    assert w.now().startswith("4개 항목 복사")
    w.pill.wait_for_timeout(1500)
    assert w.now() == SONG
    w.pill.wait_for_timeout(1300)
    assert w.pill.locator(".layer").count() == 1
    assert not w.errors, w.errors


def test_mark_goes_when_the_card_comes_up_by_itself(browser):
    """앞 카드가 사라져 저절로 보이게 된 카드는 본 것이다"""
    w = Cards(browser, mode="B")
    w.media(SPOTIFY)
    w.wait_card(SONG)
    w.fire(w.pill, "jobs", [COPY, job()])
    w.pill.wait_for_timeout(400)
    assert w.marked() == 2
    w.media()
    w.pill.wait_for_timeout(700)
    assert w.now() == COPYING and w.marked() == 1
    assert not w.errors, w.errors


def test_follows_play_pressed_in_the_list(browser):
    """멈춘 카드를 보다가 목록에서 다른 것을 재생하면, 목록을 닫은 뒤 그 카드를 보여 준다"""
    w = Cards(browser)
    other = dict(YOUTUBE, playing=False)
    w.media(other, PAUSED)
    w.wait_card(SONG)
    w.input("right")
    w.settle(500)
    w.panel.evaluate("t => [...document.querySelectorAll('.card')].find(c => c.textContent.includes(t)).querySelector('[data-a=play]').click()", VIDEO)
    w.settle(200)
    w.media(YOUTUBE, PAUSED)
    assert w.now() == SONG
    w.input("leave")
    w.fire(w.pill, "outside-click", None)
    w.pill.wait_for_timeout(1900)
    assert w.now() == VIDEO
    assert not w.errors, w.errors


def test_next_song_does_not_blink_as_paused(browser):
    """다음 곡으로 넘기는 동안 재생기는 잠깐 멈춘다. 그때마다 버튼이 재생 모양으로 바뀌었다 돌아오면 깜박여 보인다."""
    w = Cards(browser)
    w.media(SPOTIFY)
    w.wait_card(SONG)
    look = "[document.querySelector('.layer:not(.off) .t1').textContent, document.querySelector('.layer:not(.off) [data-a=play]').ariaLabel]"
    playing = w.pill.evaluate(look)[1]
    x = w.pill.locator(".layer:not(.off) [data-a=next]").bounding_box()["x"] + 14
    w.input("click", x)
    w.media(SPOTIFY)                                  # 아직 앞 곡
    after = dict(SPOTIFY, key="next", title="다음 곡", position=0, playing=False)
    w.media(after)
    w.pill.wait_for_timeout(300)
    assert w.pill.evaluate(look) == ["다음 곡", playing]
    w.media(dict(after, playing=True))
    w.pill.wait_for_timeout(100)
    assert w.pill.evaluate(look) == ["다음 곡", playing]
    # 넘긴 뒤 정말 멈춰 있으면(목록의 끝) 멈춘 모양으로 돌아온다
    w.input("click", x)
    w.media(dict(after, key="end", title="끝", playing=False))
    w.pill.wait_for_timeout(2100)
    w.media(dict(after, key="end", title="끝", playing=False))
    w.pill.wait_for_timeout(100)
    assert w.pill.evaluate(look)[1] != playing
    # 멈춰 둔 채 넘기면 그대로 멈춘 모양이다. 넘긴 직후에 멈추면 바로 멈춘 모양이 된다.
    w.input("click", x)
    w.media(dict(after, key="p", title="멈춘 곡", playing=False))
    w.pill.wait_for_timeout(100)
    assert w.pill.evaluate(look) == ["멈춘 곡", "재생"]
    w.media(dict(after, key="p", title="멈춘 곡", playing=True))
    w.input("click", x)
    w.input("click", w.pill.locator(".layer:not(.off) [data-a=play]").bounding_box()["x"] + 14)
    w.pill.wait_for_timeout(100)
    assert w.pill.evaluate(look)[1] == "재생"
    assert not w.errors, w.errors


TESTS = [test_next_song_does_not_blink_as_paused, test_card_stays_under_the_mouse, test_open_panel_keeps_its_card, test_new_job_still_shows_when_nobody_is_pointing, test_finished_out_of_sight,
         test_follows_what_starts_playing, test_follows_a_new_player, test_does_not_follow, test_unknown_progress, test_quit_button_by_program, test_names_of_programs,
         test_finished_card_waits_for_the_mouse, test_returns_after_the_job_is_done, test_mark_goes_when_the_card_comes_up_by_itself, test_follows_play_pressed_in_the_list]

if __name__ == "__main__":
    main(TESTS)
