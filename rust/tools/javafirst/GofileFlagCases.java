import java.util.*;
import java.net.*;
import java.util.concurrent.atomic.*;
import com.sun.net.httpserver.*;
import jd.plugins.*;
import jd.http.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.host.HostPluginController;
public class GofileFlagCases {
  public static void main(String[] a) throws Exception {
    org.appwork.utils.Application.setApplication(".jd_home");
    List<String> reqs = Collections.synchronizedList(new ArrayList<>());
    HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1",0),0);
    s.createContext("/download/web/1/x.bin", ex -> { reqs.add(ex.getRequestMethod()); byte[] b="abc".getBytes(); ex.getResponseHeaders().add("Content-Disposition","attachment; filename=\"x.bin\""); ex.sendResponseHeaders(200, ex.getRequestMethod().equals("HEAD")?-1:b.length); if(!ex.getRequestMethod().equals("HEAD")) ex.getResponseBody().write(b); ex.close();});
    s.start();
    String link = "http://127.0.0.1:"+s.getAddress().getPort()+"/download/web/1/x.bin";
    for (Object viruses : new Object[]{"missing", List.of(), List.of(Map.of("name","synthetic"))}) {
      reqs.clear();
      PluginForHost p = HostPluginController.getInstance().get("gofile.io").newInstance(PluginClassLoader.getInstance().getChild());
      p.setBrowser(new Browser());
      Class<?> c = p.getClass();
      java.lang.reflect.Field f = c.getDeclaredField("GUEST_TOKEN"); f.setAccessible(true); ((AtomicReference<String>)f.get(null)).set("synthetictoken");
      java.lang.reflect.Field t = c.getDeclaredField("GUEST_TOKEN_TIMESTAMP"); t.setAccessible(true); ((AtomicLong)t.get(null)).set(org.appwork.utils.Time.systemIndependentCurrentJVMTimeMillis());
      DownloadLink l = new DownloadLink(p, "x.bin", "gofile.io", "https://gofile.io/?c=abc#file=1", true);
      Map<String,Object> e = new HashMap<>();
      e.put("id","1"); e.put("name","x.bin"); e.put("size",3); e.put("link", link);
      if (!"missing".equals(viruses)) e.put("viruses", viruses);
      c.getMethod("parseFileInfo", DownloadLink.class, Account.class, Map.class).invoke(p, l, null, e);
      String outcome;
      try { p.handleFree(l); outcome = "returned"; }
      catch (PluginException ex) { outcome = "status="+ex.getLinkStatus()+" msg="+ex.getMessage(); }
      catch (Throwable ex) { boolean open = false; for (StackTraceElement el : ex.getStackTrace()) open |= el.getClassName().equals("jd.plugins.BrowserAdapter"); outcome = open ? "proceeded-to-openDownload" : "error:"+ex.getClass().getSimpleName(); }
      System.out.println("RESULT viruses="+viruses+" flag="+l.getBooleanProperty("dangerous_file",false)+" requests="+reqs+" outcome="+outcome);
    }
    System.exit(0);
  }
}
