"""Offline smoke corpus with authored parallel templates, not a human quality score."""
import argparse, json, pathlib, re, subprocess, time, urllib.request, resource
from difflib import SequenceMatcher
from itertools import product

PLACES = """the station|駅|车站
the harbor|港|港口
the library|図書館|图书馆
the museum|博物館|博物馆
the airport|空港|机场""".splitlines()
LINES = """Meet me at {}.|{}で会おう。|在{}见面吧。
How far is {}?|{}までどのくらい？|离{}还有多远？
I was heading to {}.|{}に向かっていた。|我正要去{}。
Not {} again…|また{}か…|怎么又是{}……
Is this the way to {}?|{}はこっちですか？|去{}是走这边吗？
<i>Welcome to {}.</i>|<i>{}へようこそ。</i>|<i>欢迎来到{}。</i>
Wait!~We forgot the map at {}.|待って！~{}に地図を忘れた。|等等！~我们把地图落在{}了。
Anna saw you at {}.|アンナは{}で君を見た。|安娜在{}看见你了。
I thought you said {}.|{}って言わなかった？|你不是说{}吗？
The last bus to {} leaves at 8:15.|{}行きの最終バスは8時15分に出る。|去{}的末班车八点十五分发车。
Hurry!~They just left {}.|急いで！~彼らは今{}を出た。|快！~他们刚离开{}。
Nobody knew about {}.|{}のことは誰も知らなかった。|谁也不知道{}的事。
You mean {}?|{}のこと？|你是说{}？
Do you remember {}?|{}を覚えてる？|还记得{}吗？
I miss {}.|{}が懐かしい。|我怀念{}。
They built {} in 1986.|彼らは1986年に{}を建てた。|他们在1986年建了{}。
I never made it to {}.|結局{}には行けなかった。|我最终没能去成{}。
My brother works near {}.|兄は{}の近くで働いている。|我哥哥在{}附近工作。
Take me to {}!|{}まで連れて行って！|带我去{}！
One ticket to {}, please.|{}まで一枚お願いします。|请给我一张去{}的票。""".splitlines()

def corpus():
    for i,(line,place) in enumerate(product(LINES, PLACES)):
        triple=[s.format(p).replace("~","\n") for s,p in zip(line.split("|"),place.split("|"))]
        for src,dst in [(0,2),(1,2),(2,0)]:
            yield i,src,dst,triple[src],triple[dst],place.split("|")[dst]

def dialogue():
    source = pathlib.Path(__file__).resolve().parents[2] / "crates/subbake-core/tests/fixtures/duck_and_cover_excerpt.srt"
    refs = ["<i>旁白：</i> 朋友们，千万别忘了\n小乌龟伯特刚才的动作。","我们每个人都要记住\n做同样的动作。","这就是这部影片的主题。","卧倒，掩护！","这是一部官方民防影片，\n与联邦民防管理局合作制作，","并征询了全国教育协会\n安全委员会的意见。","阿彻制片公司出品。","嘿，伯特，快出来吧，\n见见这些友善的人！"]
    for i,(block,ref) in enumerate(zip(source.read_text().strip().split("\n\n"),refs,strict=True)):
        yield i,0,2,"\n".join(block.splitlines()[2:]),ref,""

def run():
    parser=argparse.ArgumentParser()
    parser.add_argument("server")
    parser.add_argument("weights")
    parser.add_argument("result")
    parser.add_argument("--layout")
    parser.add_argument("--dialogue",action="store_true")
    args=parser.parse_args()
    def protect(line, parts=None):
        wire=json.dumps([line,parts],ensure_ascii=False)
        return json.loads(subprocess.check_output([args.layout],input=wire+"\n",text=True))
    start=time.monotonic()
    url="http://127.0.0.1:18763"
    http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
    proc=subprocess.Popen([args.server,"-m",args.weights,"--host","127.0.0.1","--port","18763","-t","6","-c","4096","-ngl","0","-np","1"])
    try:
        for _ in range(300):
            if proc.poll() is not None: raise RuntimeError("server exited")
            try:
                http.open(url+"/health",timeout=1).close()
                break
            except OSError: time.sleep(.1)
        loaded=time.monotonic()
        with open(args.result,"w") as f:
            for i,src,dst,line,reference,term in (dialogue() if args.dialogue else corpus()):
                if not args.dialogue and i%10==0: line=r"{\i1}"+line+r"{\i0}"
                tag=r"\{[^}]+\}|<[^>]+>|\n"
                target="中文" if dst==2 else "英文"
                before=time.monotonic()
                outputs=[]
                tokens=0
                for part in (protect(line) if args.layout else [line]):
                    prompt=f"将以下文本翻译为{target}，注意只需要输出翻译后的结果，不要额外解释：\n\n{part}"
                    req={"messages":[{"role":"user","content":prompt}],"temperature":0.7,"top_k":20,"top_p":0.6,"seed":42,"max_tokens":96}
                    data=json.load(http.open(url+"/v1/chat/completions",json.dumps(req).encode(),timeout=90))
                    text=data["choices"][0]["message"]["content"].strip()
                    tokens+=data["usage"]["completion_tokens"]
                    outputs.append(text)
                text=(protect(line,outputs) if args.layout else outputs[0]) or ""
                plain=re.sub(tag,"",text)
                row=dict(id=i,src=src,input=line,reference=reference,text=text,empty=not plain,tags=re.findall(tag,line)==re.findall(tag,text),term=term in text,similarity=SequenceMatcher(None,plain,re.sub(tag,"",reference)).ratio(),tokens=tokens,seconds=time.monotonic()-before)
                print(json.dumps(row,ensure_ascii=False),file=f,flush=True)
        print("load",loaded-start,"inference",time.monotonic()-loaded)
    finally:
        proc.terminate()
        proc.wait()
        u=resource.getrusage(resource.RUSAGE_CHILDREN)
        print("peak KiB",u.ru_maxrss,"cpu sec",u.ru_utime+u.ru_stime)
if __name__=="__main__":
    run()
