// Local preview of this single HTML only. Does not serve the repository.
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
const file=new URL('./index.html',import.meta.url);
const server=createServer(async(req,res)=>{
 if(!['GET','HEAD'].includes(req.method)){res.writeHead(405);res.end();return;}
 if(!['/','/index.html','/favicon.ico'].includes(req.url?.split('?')[0])){res.writeHead(404);res.end('Not found');return;}
 if(req.url==='/favicon.ico'){res.writeHead(204);res.end();return;}
 try{const html=await readFile(file);res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});res.end(req.method==='HEAD'?undefined:html);}catch{res.writeHead(500);res.end('Run python design/toyetic/build.py first.');}
});
server.listen(8768,'127.0.0.1',()=>console.log('Fuse Toyetic preview: http://127.0.0.1:8768'));
server.on('error',e=>{console.error(e.message);process.exitCode=1;});
